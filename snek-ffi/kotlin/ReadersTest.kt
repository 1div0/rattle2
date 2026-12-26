package org.kixel.rattle.moq_track

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.take
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import org.kixel.rattle.moq_track.Bindings as B

fun main() = runBlocking {
    B.Engine_new(B.Config_new(4096)).use { engine ->
        val pump = engine.readers
        val track = checkNotNull(B.Engine_open_track(engine, null, 1, true))
        fun reader() = checkNotNull(B.Engine_open_reader(engine, track, 1, 9, 100))
        val cancelled = reader()
        val early = reader()
        val live = reader()
        val abort = async(start = CoroutineStart.UNDISPATCHED) { pump.next(cancelled) }
        check(!abort.isCompleted)
        val wait = pump.Request(early)
        val flow = async(start = CoroutineStart.UNDISPATCHED) { pump.steps(live).take(2).toList() }
        check(!flow.isCompleted)
        abort.cancelAndJoin()
        check(B.Engine_poll(engine, cancelled, 0) is Step.Step_End)
        pump.change {
            val group = checkNotNull(B.Engine_begin(it, track, 1))
            checkNotNull(B.Engine_write(it, group, BytesRef.copyOf(byteArrayOf(1, 2, 3)), 0))
            check(B.Engine_finish(it, group))
        }
        // The wake was popped and delivered before this continuation even began waiting.
        check(wait.await() == Step.Step_Wait)
        check(pump.next(early) == Step.Step_Group(1))
        val steps = flow.await()
        check(steps.first() == Step.Step_Group(1))
        check(steps.last() is Step.Step_Chunk)
        check(B.Engine_poll(engine, live, 0) is Step.Step_End)
        pump.change { B.Engine_close_track(it, track) }
        check(pump.steps(early).toList().last() is Step.Step_End)
        check(B.Engine_pop_woken(engine) == null)
    }
    println("Cancellation, wake before await, Flow and reader cleanup passed")
}
