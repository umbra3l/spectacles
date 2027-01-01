package com.umbra3l.spectacles.nativeapp

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater
import com.umbra3l.spectacles.nativeapp.ui.theme.StillwaterType

private enum class AuthAction { SignIn, Register }

@Composable
fun SyncScreen(
    sync: SyncState,
    onBack: () -> Unit,
    onSignIn: (serverUrl: String, username: String, password: String) -> Unit,
    onRegister: (serverUrl: String, username: String, password: String) -> Unit,
    onSyncNow: () -> Unit,
    onSignOut: () -> Unit,
) {
    BackHandler(onBack = onBack)
    val colors = Stillwater.colors
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(colors.canvas)
            .verticalScroll(rememberScrollState())
            .imePadding()
            .padding(start = 20.dp, end = 20.dp, top = 10.dp, bottom = 28.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            BackButton(onBack)
            Spacer(Modifier.width(8.dp))
            Text(text = "Sync & account", style = StillwaterType.title, color = colors.ink)
        }
        Spacer(Modifier.height(18.dp))
        when {
            !sync.statusLoaded -> Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 40.dp),
                contentAlignment = Alignment.Center,
            ) {
                CircularProgressIndicator(
                    color = colors.accent,
                    strokeWidth = 3.dp,
                    modifier = Modifier.size(28.dp),
                )
            }
            sync.info?.configured == true -> SignedIn(sync, onSyncNow, onSignOut)
            else -> SignedOut(sync, onSignIn, onRegister)
        }
    }
}

@Composable
private fun SignedOut(
    sync: SyncState,
    onSignIn: (serverUrl: String, username: String, password: String) -> Unit,
    onRegister: (serverUrl: String, username: String, password: String) -> Unit,
) {
    val colors = Stillwater.colors
    var serverUrl by rememberSaveable { mutableStateOf(sync.initialServerUrl()) }
    var username by rememberSaveable { mutableStateOf("") }
    // Keep the password out of saved instance state.
    var password by remember { mutableStateOf("") }
    var action by remember { mutableStateOf<AuthAction?>(null) }
    val busy = sync.busy
    val canSubmit = serverUrl.isNotBlank() && username.isNotBlank() && password.isNotEmpty() && !busy
    val errorText = sync.error
    val messageText = sync.message

    LaunchedEffect(busy) {
        if (!busy) action = null
    }

    Text(
        text = "Sign in to your Spectacles server to sync your library, progress, notes and collections across devices.",
        style = StillwaterType.body,
        color = colors.ink2,
    )
    Spacer(Modifier.height(18.dp))
    SyncField(
        value = serverUrl,
        onChange = { serverUrl = it },
        label = "Server URL",
        placeholder = "http://192.168.x.x:8787",
        enabled = !busy,
        keyboardType = KeyboardType.Uri,
    )
    Spacer(Modifier.height(10.dp))
    SyncField(
        value = username,
        onChange = { username = it },
        label = "Username",
        placeholder = "Your username",
        enabled = !busy,
        keyboardType = KeyboardType.Text,
    )
    Spacer(Modifier.height(10.dp))
    SyncField(
        value = password,
        onChange = { password = it },
        label = "Password",
        placeholder = "Your password",
        enabled = !busy,
        keyboardType = KeyboardType.Password,
        password = true,
    )
    if (errorText != null) {
        Spacer(Modifier.height(12.dp))
        Text(text = errorText, style = StillwaterType.body, color = colors.danger)
    }
    if (messageText != null) {
        Spacer(Modifier.height(12.dp))
        Text(text = messageText, style = StillwaterType.body, color = colors.accent)
    }
    Spacer(Modifier.height(20.dp))
    PrimaryAction(
        text = "Sign in",
        busyText = "Signing in…",
        busy = busy && action == AuthAction.SignIn,
        enabled = canSubmit,
        onClick = {
            action = AuthAction.SignIn
            onSignIn(serverUrl, username, password)
        },
    )
    Spacer(Modifier.height(10.dp))
    SecondaryAction(
        text = "Create account",
        busyText = "Creating account…",
        busy = busy && action == AuthAction.Register,
        enabled = canSubmit,
        onClick = {
            action = AuthAction.Register
            onRegister(serverUrl, username, password)
        },
    )
    Spacer(Modifier.height(16.dp))
    Text(
        text = "Both devices need the same server and account. Sign in over Wi-Fi or LAN; on Android 17 and later, allow local network access when asked — sync only talks to your own server.",
        style = StillwaterType.meta,
        color = colors.ink3,
    )
}

@Composable
private fun SignedIn(sync: SyncState, onSyncNow: () -> Unit, onSignOut: () -> Unit) {
    val colors = Stillwater.colors
    val info = sync.info ?: return
    val working = sync.busy || sync.syncing
    val errorText = sync.error
    val messageText = sync.message

    SyncFact("Server", info.serverUrl)
    SyncFact("Account", info.username.ifBlank { "—" })
    SyncFact("Last sync", formatLastSync(info.lastSyncAt))
    SyncFact("Waiting", pendingChangesLabel(info.pending))
    if (errorText != null) {
        Spacer(Modifier.height(12.dp))
        Text(text = errorText, style = StillwaterType.body, color = colors.danger)
    }
    if (messageText != null) {
        Spacer(Modifier.height(12.dp))
        Text(text = messageText, style = StillwaterType.body, color = colors.accent)
    }
    Spacer(Modifier.height(20.dp))
    PrimaryAction(
        text = "Sync now",
        busyText = "Syncing…",
        busy = sync.syncing,
        enabled = !working,
        onClick = onSyncNow,
    )
    Spacer(Modifier.height(10.dp))
    SecondaryAction(
        text = "Sign out",
        busyText = "Signing out…",
        busy = sync.busy,
        enabled = !working,
        onClick = onSignOut,
    )
}

@Composable
private fun SyncFact(label: String, value: String) {
    val colors = Stillwater.colors
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 10.dp),
    ) {
        Text(text = label, style = StillwaterType.meta, color = colors.ink3)
        Spacer(Modifier.height(3.dp))
        Text(text = value, style = StillwaterType.body, color = colors.ink)
    }
    HorizontalDivider(color = colors.line)
}

@Composable
private fun SyncField(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    placeholder: String,
    enabled: Boolean,
    keyboardType: KeyboardType,
    password: Boolean = false,
) {
    val colors = Stillwater.colors
    OutlinedTextField(
        value = value,
        onValueChange = onChange,
        enabled = enabled,
        singleLine = true,
        textStyle = StillwaterType.body,
        label = { Text(text = label, style = StillwaterType.count) },
        placeholder = { Text(text = placeholder, style = StillwaterType.body, color = colors.ink3) },
        visualTransformation = if (password) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = KeyboardOptions(keyboardType = keyboardType),
        shape = RoundedCornerShape(12.dp),
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = colors.accent,
            unfocusedBorderColor = colors.lineStrong,
            disabledBorderColor = colors.line,
            focusedContainerColor = colors.raised,
            unfocusedContainerColor = colors.raised,
            disabledContainerColor = colors.surface,
            focusedTextColor = colors.ink,
            unfocusedTextColor = colors.ink,
            disabledTextColor = colors.ink2,
            cursorColor = colors.accent,
            focusedLabelColor = colors.accent,
            unfocusedLabelColor = colors.ink2,
            disabledLabelColor = colors.ink3,
        ),
        modifier = Modifier.fillMaxWidth(),
    )
}

@Composable
private fun PrimaryAction(
    text: String,
    busyText: String,
    busy: Boolean,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val colors = Stillwater.colors
    Button(
        onClick = onClick,
        enabled = enabled && !busy,
        shape = RoundedCornerShape(999.dp),
        colors = ButtonDefaults.buttonColors(
            containerColor = colors.accent,
            contentColor = colors.onAccent,
            disabledContainerColor = colors.sunken,
            disabledContentColor = colors.ink2,
        ),
        contentPadding = PaddingValues(horizontal = 22.dp, vertical = 13.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        if (busy) {
            CircularProgressIndicator(
                color = LocalContentColor.current,
                strokeWidth = 2.dp,
                modifier = Modifier.size(15.dp),
            )
            Spacer(Modifier.width(8.dp))
        }
        Text(text = if (busy) busyText else text, style = StillwaterType.button)
    }
}

@Composable
private fun SecondaryAction(
    text: String,
    busyText: String,
    busy: Boolean,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val colors = Stillwater.colors
    OutlinedButton(
        onClick = onClick,
        enabled = enabled && !busy,
        shape = RoundedCornerShape(999.dp),
        border = BorderStroke(1.dp, colors.lineStrong),
        colors = ButtonDefaults.outlinedButtonColors(
            contentColor = colors.ink,
            disabledContentColor = colors.ink2,
        ),
        contentPadding = PaddingValues(horizontal = 22.dp, vertical = 13.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        if (busy) {
            CircularProgressIndicator(
                color = LocalContentColor.current,
                strokeWidth = 2.dp,
                modifier = Modifier.size(15.dp),
            )
            Spacer(Modifier.width(8.dp))
        }
        Text(text = if (busy) busyText else text, style = StillwaterType.button)
    }
}
