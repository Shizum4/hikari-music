// the steps of signing in to Spotify inside the app (email then the code Spotify mails, or a password), shown by the sign-in sheet

package com.mochyy.mochymusic.spotify.account

import android.content.Context
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import timber.log.Timber

class SpotifyLoginFlow internal constructor(
    private val context: Context,
    private val scope: CoroutineScope,
    private val onSignedIn: (SpotifySessionHandle) -> Unit,
) {
    sealed interface Stage {
        data object Idle : Stage
        data object Working : Stage
        data class NeedCode(val length: Int) : Stage
        data class Failed(val message: String) : Stage
    }

    private val _stage = MutableStateFlow<Stage>(Stage.Idle)
    val stage: StateFlow<Stage> = _stage.asStateFlow()

    private var job: Job? = null
    private var answer: CompletableDeferred<String>? = null

    fun signInWithEmail(email: String) = start { session, code -> session.connectEmail(email, code) }

    fun signInWithPassword(username: String, password: String) = start { session, code -> session.connect(username, password, code) }

    fun submitCode(code: String) {
        val waiting = answer ?: return
        if (code.isBlank()) return
        _stage.value = Stage.Working
        waiting.complete(code.trim())
    }

    fun reset() {
        job?.cancel()
        answer = null
        _stage.value = Stage.Idle
    }

    private fun start(login: suspend (SpotifySession, suspend (Int) -> String) -> Unit) {
        job?.cancel()
        _stage.value = Stage.Working
        job = scope.launch(Dispatchers.IO) {
            val session = SpotifyAccounts.begin(context)
            try {
                login(session) { length ->
                    val pending = CompletableDeferred<String>()
                    answer = pending
                    _stage.value = Stage.NeedCode(length)
                    pending.await()
                }
                SpotifyAccounts.attach(session)
                onSignedIn(SpotifySessionHandle(session))
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                Timber.tag("SpotifyLogin").w("sign-in failed: %s", failure.message)
                _stage.value = Stage.Failed(failure.message ?: "Couldn't sign in to Spotify.")
            }
        }
    }
}

/** an opened Spotify session, passed around without exposing its internals */
class SpotifySessionHandle internal constructor(internal val session: SpotifySession)
