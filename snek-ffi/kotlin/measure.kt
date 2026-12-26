import org.kixel.rattle.slab.Bindings
import org.kixel.rattle.slab.BytesRef
import java.util.concurrent.TimeUnit

fun main() {
    val bytes = BytesRef.copyOf(ByteArray(1200))
    repeat(10_000) { Bindings.cache_cases(bytes) }
    val start = System.nanoTime()
    repeat(100_000) { Bindings.cache_cases(bytes) }
    val elapsed = System.nanoTime() - start
    println("kotlin-jni cache_cases 100000 ${TimeUnit.NANOSECONDS.toMicros(elapsed)} us")
    bytes.close()
}
