
package io.github.shizum4.hikarimusic.shared.deviceconnect

class EcKeyPair(
    val publicKeyUncompressed: ByteArray,
    val privateKeyPkcs8: ByteArray,
)

expect object DeviceCrypto {
    fun generateEcKeyPair(): EcKeyPair

    fun deriveSharedSecret(
        privateKeyPkcs8: ByteArray,
        peerPublicUncompressed: ByteArray,
    ): ByteArray

    fun hkdfSha256(
        ikm: ByteArray,
        salt: ByteArray?,
        info: ByteArray,
    ): ByteArray

    fun aesGcmEncrypt(
        key: ByteArray,
        plaintext: ByteArray,
        associatedData: ByteArray,
    ): ByteArray

    fun aesGcmDecrypt(
        key: ByteArray,
        data: ByteArray,
        associatedData: ByteArray,
    ): ByteArray

    fun hmacSha256(
        key: ByteArray,
        data: ByteArray,
    ): ByteArray

    fun sha256(data: ByteArray): ByteArray

    fun secureRandomBytes(n: Int): ByteArray
}
