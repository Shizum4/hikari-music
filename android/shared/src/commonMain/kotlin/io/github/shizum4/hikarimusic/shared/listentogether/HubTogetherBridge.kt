
package io.github.shizum4.hikarimusic.shared.listentogether

import io.github.shizum4.hikarimusic.shared.listentogether.network.BufferCompletePayload
import io.github.shizum4.hikarimusic.shared.listentogether.network.BufferReadyPayload
import io.github.shizum4.hikarimusic.shared.listentogether.network.CreateRoomPayload
import io.github.shizum4.hikarimusic.shared.listentogether.network.ErrorPayload
import io.github.shizum4.hikarimusic.shared.listentogether.network.HubClientFrame
import io.github.shizum4.hikarimusic.shared.listentogether.network.HubFrame
import io.github.shizum4.hikarimusic.shared.listentogether.network.HubTogetherCodec
import io.github.shizum4.hikarimusic.shared.listentogether.network.JoinApprovedPayload
import io.github.shizum4.hikarimusic.shared.listentogether.network.JoinRoomPayload
import io.github.shizum4.hikarimusic.shared.listentogether.network.MessageTypes
import io.github.shizum4.hikarimusic.shared.listentogether.network.PlaybackActionPayload
import io.github.shizum4.hikarimusic.shared.listentogether.network.PlaybackActions
import io.github.shizum4.hikarimusic.shared.listentogether.network.ReconnectPayload
import io.github.shizum4.hikarimusic.shared.listentogether.network.ReconnectedPayload
import io.github.shizum4.hikarimusic.shared.listentogether.network.RoomCreatedPayload
import io.github.shizum4.hikarimusic.shared.listentogether.network.RoomState
import io.github.shizum4.hikarimusic.shared.listentogether.network.SyncStatePayload
import io.github.shizum4.hikarimusic.shared.listentogether.network.TrackInfo
import io.github.shizum4.hikarimusic.shared.listentogether.network.UserInfo
import io.github.shizum4.hikarimusic.shared.listentogether.network.UserJoinedPayload
import io.github.shizum4.hikarimusic.shared.listentogether.network.UserLeftPayload

internal class HubTogetherBridge(
    private val name: () -> String,
) {
    private enum class Pending { CREATE, JOIN, REJOIN }

    private var pending: Pending? = null
    private var host = false
    private var room: String? = null
    private var member: String? = null
    private var members = emptyList<String>()
    private var track: TrackInfo? = null
    private var playing = false
    private var position = 0L
    private var queue: HubFrame.Queue? = null
    private var state: HubFrame.State? = null
    private var revision = 0L

    class Outgoing(
        val frames: List<String> = emptyList(),
        val local: List<Pair<String, Any?>> = emptyList(),
    )

    class Incoming(
        val messages: List<Pair<String, Any?>>,
        val hubNow: Long? = null,
    )

    fun toHub(
        type: String,
        payload: Any?,
    ): Outgoing =
        when (type) {
            MessageTypes.CREATE_ROOM -> {
                pending = Pending.CREATE
                host = true
                frames(HubClientFrame.Join("", (payload as? CreateRoomPayload)?.username ?: name()))
            }

            MessageTypes.JOIN_ROOM -> {
                val join = payload as JoinRoomPayload
                pending = Pending.JOIN
                host = false
                if (!HubTogetherCodec.isRoomCode(join.roomCode)) {
                    Outgoing(local = listOf(MessageTypes.ERROR to ErrorPayload(ROOM_NOT_FOUND, CLOSED_ROOM)))
                } else {
                    frames(HubClientFrame.Join(join.roomCode, join.username))
                }
            }

            MessageTypes.RECONNECT -> {
                val token = parseToken((payload as ReconnectPayload).sessionToken)
                if (token == null) {
                    Outgoing(local = listOf(MessageTypes.ERROR to ErrorPayload("session_not_found", CLOSED_ROOM)))
                } else {
                    pending = Pending.REJOIN
                    host = token.third
                    frames(HubClientFrame.Join(token.first, name(), token.second))
                }
            }

            MessageTypes.LEAVE_ROOM -> {
                frames(HubClientFrame.Leave)
            }

            MessageTypes.PLAYBACK_ACTION -> {
                playbackAction(payload as PlaybackActionPayload)
            }

            MessageTypes.BUFFER_READY -> {
                Outgoing(local = listOf(MessageTypes.BUFFER_COMPLETE to BufferCompletePayload((payload as BufferReadyPayload).trackId)))
            }

            else -> {
                Outgoing()
            }
        }

    fun fromHub(text: String): Incoming =
        when (val frame = HubTogetherCodec.decode(text)) {
            null -> Incoming(emptyList())
            is HubFrame.Welcome -> welcome(frame)
            is HubFrame.State -> if (host) Incoming(emptyList()) else Incoming(listOf(sync(state = frame)))
            is HubFrame.Queue -> if (host) Incoming(emptyList()) else Incoming(listOf(sync(queue = frame)))
            is HubFrame.Members -> Incoming(membersChanged(frame.members))
            is HubFrame.Chat -> Incoming(emptyList())
            is HubFrame.Error -> Incoming(listOf(MessageTypes.ERROR to error(frame.error)))
        }

    private fun welcome(frame: HubFrame.Welcome): Incoming {
        room = frame.room
        member = frame.member
        members = frame.members
        state = frame.state
        queue = frame.queue
        val token = "${frame.room}$SEPARATOR${frame.member}$SEPARATOR${if (host) HOST else GUEST}"
        val roomState = roomState(frame)
        val message =
            when (pending) {
                Pending.CREATE -> MessageTypes.ROOM_CREATED to RoomCreatedPayload(frame.room, frame.member, token)
                Pending.REJOIN -> MessageTypes.RECONNECTED to ReconnectedPayload(frame.room, frame.member, roomState, host)
                Pending.JOIN, null -> MessageTypes.JOIN_APPROVED to JoinApprovedPayload(frame.room, frame.member, token, roomState)
            }
        pending = null
        return Incoming(listOf(message), hubNow = frame.now)
    }

    private fun roomState(frame: HubFrame.Welcome): RoomState {
        val self = member.orEmpty()
        val others = othersOf(frame.members)
        val users = listOf(UserInfo(self, name(), host)) + others.mapIndexed { index, it -> UserInfo(userId(it), it, !host && index == 0) }
        val hostId = if (host) self else others.firstOrNull()?.let(::userId) ?: self
        return RoomState(
            roomCode = frame.room,
            hostId = hostId,
            users = users,
            currentTrack = frame.state?.track,
            isPlaying = frame.state?.playing ?: false,
            position = frame.state?.position ?: 0L,
            lastUpdate = frame.state?.at ?: frame.now,
            queue = upcoming(frame.queue, frame.state?.track),
            revision = ++revision,
        )
    }

    private fun sync(
        state: HubFrame.State? = this.state,
        queue: HubFrame.Queue? = this.queue,
    ): Pair<String, Any?> {
        this.state = state
        this.queue = queue
        return MessageTypes.SYNC_STATE to
            SyncStatePayload(
                currentTrack = state?.track,
                isPlaying = state?.playing ?: false,
                position = state?.position ?: 0L,
                lastUpdate = state?.at ?: 0L,
                queue = upcoming(queue, state?.track),
                revision = ++revision,
            )
    }

    private fun membersChanged(now: List<String>): List<Pair<String, Any?>> {
        val before = othersOf(members)
        val after = othersOf(now)
        members = now
        val left = before.toMutableList().apply { after.forEach { remove(it) } }
        val joined = after.toMutableList().apply { before.forEach { remove(it) } }
        return left.map { MessageTypes.USER_LEFT to UserLeftPayload(userId(it), it) } +
            joined.map { MessageTypes.USER_JOINED to UserJoinedPayload(userId(it), it) }
    }

    private fun othersOf(names: List<String>): List<String> = names.toMutableList().apply { remove(HubTogetherCodec.cleanName(name())) }

    private fun playbackAction(action: PlaybackActionPayload): Outgoing {
        if (!host) return Outgoing()
        val frames = mutableListOf<HubClientFrame>()
        when (action.action) {
            PlaybackActions.CHANGE_TRACK -> {
                track = action.trackInfo
                position = action.position ?: 0L
                stateFrame()?.let(frames::add)
                queueFrame(action.queue)?.let(frames::add)
            }

            PlaybackActions.PLAY, PlaybackActions.PAUSE -> {
                playing = action.action == PlaybackActions.PLAY
                position = action.position ?: position
                stateFrame()?.let(frames::add)
            }

            PlaybackActions.SEEK -> {
                position = action.position ?: position
                stateFrame()?.let(frames::add)
            }

            PlaybackActions.SYNC_QUEUE -> {
                queueFrame(action.queue)?.let(frames::add)
            }
        }
        return Outgoing(frames.map(HubTogetherCodec::encode))
    }

    private fun stateFrame(): HubClientFrame? =
        track?.takeIf { HubTogetherCodec.isShareable(it.id) }?.let { HubClientFrame.State(it, position, playing) }

    private fun queueFrame(upcoming: List<TrackInfo>?): HubClientFrame? {
        val current = track?.takeIf { HubTogetherCodec.isShareable(it.id) } ?: return null
        val rest = upcoming.orEmpty().filter { HubTogetherCodec.isShareable(it.id) }
        return HubClientFrame.Queue((listOf(current) + rest).take(HubTogetherCodec.MAX_QUEUE), 0)
    }

    private fun upcoming(
        queue: HubFrame.Queue?,
        current: TrackInfo?,
    ): List<TrackInfo> {
        val tracks = queue?.tracks ?: return emptyList()
        val index = current?.let { track -> tracks.indexOfFirst { it.id == track.id }.takeIf { it >= 0 } } ?: queue.index
        return tracks.drop(index + 1)
    }

    private fun error(message: String): ErrorPayload =
        when (message) {
            CLOSED_ROOM -> ErrorPayload(if (pending == Pending.REJOIN) "session_not_found" else ROOM_NOT_FOUND, message)
            else -> ErrorPayload("hub_error", message)
        }

    private fun frames(vararg frames: HubClientFrame) = Outgoing(frames.map(HubTogetherCodec::encode))

    private fun userId(name: String) = "$MEMBER_PREFIX$name"

    companion object {
        private const val SEPARATOR = ':'
        private const val HOST = "h"
        private const val GUEST = "g"
        private const val MEMBER_PREFIX = "hub-"
        private const val ROOM_NOT_FOUND = "room_not_found"
        private const val CLOSED_ROOM = "That room is closed"

        fun parseToken(token: String): Triple<String, String, Boolean>? {
            val parts = token.split(SEPARATOR)
            if (parts.size != 3 || !HubTogetherCodec.isRoomCode(parts[0]) || parts[2] !in setOf(HOST, GUEST)) return null
            return Triple(parts[0], parts[1], parts[2] == HOST)
        }
    }
}
