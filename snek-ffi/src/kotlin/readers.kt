// Written by snek ffi. The only native state of a wait is its numeric key.
package org.kixel.rattle.PREFIX

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow

/** Route all mutations through change while readers are active. Only this pump drains POP. */
class ReaderPump internal constructor(private val engine: ENGINE) {
    private val pending = mutableMapOf<Long, CompletableDeferred<Unit>>()
    private var next = 0L

    // Never resume a continuation under the engine lock. A wake may happen between poll
    // and await, and CompletableDeferred remembers it even when nobody is suspended yet.
    fun <T> change(operation: (ENGINE) -> T): T {
        val ready = mutableListOf<CompletableDeferred<Unit>>()
        try {
            return synchronized(this) {
                try { operation(engine) } finally {
                    while (true) {
                        val token = Bindings.POP(engine) ?: break
                        pending.remove(token)?.let(ready::add)
                    }
                }
            }
        } finally { ready.forEach { it.complete(Unit) } }
    }

    internal inner class Request(private val reader: READER) {
        private val signal = CompletableDeferred<Unit>()
        private val token: Long
        private val step: STEP

        init {
            synchronized(this@ReaderPump) {
                do { next++ } while (next in pending)
                token = next
                step = Bindings.POLL(engine, reader, token)
                if (step is STEP.STEP_Wait) pending[token] = signal
            }
        }

        suspend fun await(): STEP {
            if (step !is STEP.STEP_Wait) return step
            try {
                signal.await()
                return STEP.STEP_Wait
            } finally {
                synchronized(this@ReaderPump) { pending.remove(token) }
            }
        }
    }

    suspend fun next(reader: READER): STEP {
        try {
            while (true) {
                val step = Request(reader).await()
                if (step !is STEP.STEP_Wait) return step
            }
        } catch (cancelled: kotlinx.coroutines.CancellationException) {
            change { Bindings.CLOSE(it, reader) }
            throw cancelled
        }
    }

    /** Owns the reader until end, cancellation or a downstream operator such as take. */
    fun steps(reader: READER): Flow<STEP> = flow {
        try {
            while (true) {
                val step = next(reader)
                emit(step)
                if (step is STEP.STEP_End) break
            }
        } finally { change { Bindings.CLOSE(it, reader) } }
    }
}
