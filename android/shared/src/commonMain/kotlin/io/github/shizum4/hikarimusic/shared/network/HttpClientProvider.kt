package io.github.shizum4.hikarimusic.shared.network

import io.ktor.client.HttpClient

expect fun createHttpClient(): HttpClient
