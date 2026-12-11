package io.github.shizum4.hikarimusic.shared.ui.components

internal class ModalSheetWindowState {
    private var wasRequested = false
    private var hasBeenVisible = false

    fun shouldMount(
        requestedVisible: Boolean,
        sheetVisible: Boolean,
    ): Boolean {
        if (requestedVisible && !wasRequested) hasBeenVisible = false
        wasRequested = requestedVisible
        if (sheetVisible) hasBeenVisible = true
        return sheetVisible || (requestedVisible && !hasBeenVisible)
    }
}
