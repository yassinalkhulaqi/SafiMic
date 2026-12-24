package com.safimic.app

import java.util.concurrent.CopyOnWriteArrayList

/** Live connection state shared between the service and the UI. */
object LinkStatus {
    data class State(
        val running: Boolean = false,
        val state: LinkClient.State = LinkClient.State.IDLE,
        val detail: String = "",
        val address: String = "",
        val level: Float = 0f,
        val peakDb: Float = -60f,
        val muted: Boolean = false,
        val usb: Boolean = false,
        val pairedName: String = "",
    )

    @Volatile
    var current = State()
        private set

    private val listeners = CopyOnWriteArrayList<(State) -> Unit>()

    fun addListener(listener: (State) -> Unit) {
        listeners.add(listener)
        listener(current)
    }

    fun removeListener(listener: (State) -> Unit) {
        listeners.remove(listener)
    }

    fun update(change: (State) -> State) {
        synchronized(this) {
            current = change(current)
        }
        val snapshot = current
        for (listener in listeners) listener(snapshot)
    }

    fun reset() {
        update { State() }
    }
}
