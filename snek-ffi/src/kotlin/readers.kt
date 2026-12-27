// Written by snek ffi. The only native state of a wait is its numeric key.
package org.kixel.rattle.PREFIX

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow

/** A snapshot. Only a Chunk carries bytes. */
class ReaderStep internal constructor(val step: STEP, val bytes: ByteArray?)

/**
 * Run all engine commands through this pump while it is in use. The pump owns
 * POLL, HOLD and POP and their shared token space. Use one consumer per reader
 * and one writer per group.
 */
class ReaderPump internal constructor(private val engine: ENGINE) {
    private val pending = mutableMapOf<Long, CompletableDeferred<Unit>>()
    private var next = 0L
    private var stopped = false

    // Never resume a continuation under the engine lock. A wake may happen between poll
    // and await, and CompletableDeferred remembers it even when nobody is suspended yet.
    fun <T> change(operation: (ENGINE) -> T): T {
        val ready = mutableListOf<CompletableDeferred<Unit>>()
        try {
            return synchronized(this) {
                if (stopped) throw CancellationException("Engine closed")
                try { operation(engine) } finally {
                    while (!stopped) {
                        val token = Bindings.POP(engine) ?: break
                        pending.remove(token)?.let(ready::add)
                    }
                }
            }
        } finally { ready.forEach { it.complete(Unit) } }
    }

    internal fun shutdown() {
        val waiting = synchronized(this) {
            if (stopped) return
            Bindings.END(engine)
            while (Bindings.POP(engine) != null) {}
            stopped = true
            pending.values.toList().also { pending.clear() }
        }
        // The following Lifetime close ends the native engine. Wake every coroutine
        // directly, including any whose waker was detached from the native queue.
        waiting.forEach { it.cancel(CancellationException("Engine closed")) }
    }

    // Install the signal before change drains the queue. A poll may also free a writer.
    internal inner class Request<T : Any>(command: (ENGINE, Long) -> T?) {
        private val signal = CompletableDeferred<Unit>()
        private var token = 0L
        private val result: T?

        init {
            val ready = mutableListOf<CompletableDeferred<Unit>>()
            synchronized(this@ReaderPump) {
                check(!stopped) { "Engine closed" }
                do { next++ } while (next in pending)
                token = next
                pending[token] = signal
                result = try { command(engine, token) } catch (failure: Throwable) {
                    pending.remove(token)
                    throw failure
                } finally {
                    while (!stopped) {
                        val waker = Bindings.POP(engine) ?: break
                        pending.remove(waker)?.let(ready::add)
                    }
                }
                if (result != null) pending.remove(token)
            }
            ready.forEach { it.complete(Unit) }
        }

        suspend fun await(): T? {
            if (result != null) return result
            try { signal.await() }
            finally { synchronized(this@ReaderPump) { pending.remove(token) } }
            return null
        }
    }

    /** Wait until the writer may proceed. A wake means to check again. */
    suspend fun hold(group: GROUP, partial: Long, window: Long) {
        while (true) {
            currentCoroutineContext().ensureActive()
            if (Request { e, token ->
                if (Bindings.HOLD(e, group, partial, window, token)) null else Unit
            }.await() != null) return
        }
    }

    internal fun request(reader: READER) = Request { e, token ->
        when (val step = Bindings.POLL(e, reader, token)) {
            is STEP.STEP_Wait -> null
            // Copy under the lock before even POP can invalidate the engine loan.
            is STEP.STEP_Chunk -> ReaderStep(step, checkNotNull(Bindings.BYTES(e.asRef(), reader)).copy())
            else -> ReaderStep(step, null)
        }
    }

    private fun closeReader(reader: READER) {
        try { change { Bindings.CLOSE(it, reader) } }
        catch (closed: CancellationException) { if (!synchronized(this) { stopped }) throw closed }
    }

    /** Copy the next chunk, if any. Cancellation retires this reader. */
    suspend fun nextCopy(reader: READER): ReaderStep {
        try {
            while (true) {
                currentCoroutineContext().ensureActive()
                request(reader).await()?.let { return it }
            }
        } catch (cancelled: CancellationException) {
            closeReader(reader)
            throw cancelled
        }
    }

    /** Owns the reader until end, cancellation or a downstream operator such as take. */
    fun stepsCopy(reader: READER): Flow<ReaderStep> = flow {
        try {
            while (true) {
                val result = nextCopy(reader)
                emit(result)
                if (result.step is STEP.STEP_End) break
            }
        } finally { closeReader(reader) }
    }
}
