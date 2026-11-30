package io.github.shizum4.hikarimusic.shared.recognition

class NoRecognitionMatchException(
    message: String,
) : IllegalStateException(message)

class RecognitionUserException(
    message: String,
) : IllegalStateException(message)
