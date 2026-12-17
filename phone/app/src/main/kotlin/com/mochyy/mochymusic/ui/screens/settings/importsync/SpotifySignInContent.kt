// the Spotify sign-in shown in place of a web page: email then the code Spotify mails, or a username and password

package com.mochyy.mochymusic.ui.screens.settings.importsync

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.mochyy.mochymusic.spotify.account.SpotifyLoginFlow

@Composable
fun SpotifySignInContent(login: SpotifyLoginFlow, modifier: Modifier = Modifier) {
    val stage by login.stage.collectAsState()
    var email by rememberSaveable { mutableStateOf("") }
    var code by rememberSaveable { mutableStateOf("") }
    var username by rememberSaveable { mutableStateOf("") }
    var password by rememberSaveable { mutableStateOf("") }
    var usePassword by rememberSaveable { mutableStateOf(false) }

    Column(
        modifier = modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        when (val current = stage) {
            SpotifyLoginFlow.Stage.Working -> {
                Spacer(Modifier.height(24.dp))
                CircularProgressIndicator(Modifier.align(Alignment.CenterHorizontally))
                Text(
                    "Talking to Spotify…",
                    style = MaterialTheme.typography.bodyLarge,
                    modifier = Modifier.align(Alignment.CenterHorizontally),
                )
            }

            is SpotifyLoginFlow.Stage.NeedCode -> {
                Text("Check your email", style = MaterialTheme.typography.titleLarge)
                Text(
                    "Spotify sent a ${current.length} digit code to $email. Type it here.",
                    style = MaterialTheme.typography.bodyMedium,
                )
                OutlinedTextField(
                    value = code,
                    onValueChange = { code = it.filter(Char::isLetterOrDigit).take(12) },
                    label = { Text("Code") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    modifier = Modifier.fillMaxWidth(),
                )
                Button(onClick = { login.submitCode(code) }, enabled = code.isNotBlank(), modifier = Modifier.fillMaxWidth()) {
                    Text("Continue")
                }
                TextButton(onClick = login::reset) { Text("Start again") }
            }

            else -> {
                Text("Sign in to Spotify", style = MaterialTheme.typography.titleLarge)
                Text(
                    "Hikari signs in the way the Spotify app does and keeps the session encrypted on this device.",
                    style = MaterialTheme.typography.bodyMedium,
                )
                if (current is SpotifyLoginFlow.Stage.Failed) {
                    Text(current.message, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
                }
                if (!usePassword) {
                    OutlinedTextField(
                        value = email,
                        onValueChange = { email = it },
                        label = { Text("Spotify email") },
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Email),
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Button(
                        onClick = { login.signInWithEmail(email) },
                        enabled = email.contains('@'),
                        modifier = Modifier.fillMaxWidth(),
                    ) { Text("Send me a code") }
                    TextButton(onClick = { usePassword = true }) { Text("Use a password instead") }
                } else {
                    OutlinedTextField(
                        value = username,
                        onValueChange = { username = it },
                        label = { Text("Email or username") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = password,
                        onValueChange = { password = it },
                        label = { Text("Password") },
                        singleLine = true,
                        visualTransformation = PasswordVisualTransformation(),
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Button(
                        onClick = { login.signInWithPassword(username, password) },
                        enabled = username.isNotBlank() && password.isNotEmpty(),
                        modifier = Modifier.fillMaxWidth(),
                    ) { Text("Sign in") }
                    TextButton(onClick = { usePassword = false }) { Text("Use an email code instead") }
                }
            }
        }
    }
}
