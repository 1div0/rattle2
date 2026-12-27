import java.nio.ByteBuffer;
import java.util.Arrays;
import org.kixel.rattle.slab.Bindings;
import org.kixel.rattle.slab.BindingError;
import org.kixel.rattle.slab.Bytes;
import org.kixel.rattle.slab.BytesRef;

public final class Caller {
    public static void main(String[] args) {
        var input = ByteBuffer.allocateDirect(3).put(new byte[] {0, 1, 2}).flip().position(1);
        BytesRef source = BytesRef.view(input);
        Bytes bytes = Bindings.Bytes_clone(source);
        BytesRef stale = bytes.asRef();
        if (!Arrays.equals(stale.copy(), new byte[] {1, 2})) throw new AssertionError();
        bytes.asMut().write(new byte[] {3, 4});
        try {
            stale.copy();
            throw new AssertionError("Stale loan still works");
        } catch (BindingError expected) {
            if (expected.getStatus() != 6 || !expected.getMessage().contains("invalid")) throw expected;
        }
        BytesRef fresh = bytes.asRef();
        if (!Arrays.equals(fresh.copy(), new byte[] {3, 4})) throw new AssertionError();
        bytes.close();
        bytes.close();
        try {
            fresh.copy();
            throw new AssertionError("Closed handle still works");
        } catch (IllegalStateException expected) {}
        try (var slab = Bindings.StreamSlab_new(65536, 2)) {
            var tail = Bindings.StreamSlab_tail(slab, 3);
            if (tail.getSize() <= 3) throw new AssertionError("Expected spare room");
            tail.write(new byte[] {1, 2});
            tail.write(new byte[] {3}, 2);
            try {
                tail.write(new byte[] {4}, tail.getSize());
                throw new AssertionError("Wrote beyond loan");
            } catch (IllegalArgumentException expected) {}
            try (var slice = Bindings.StreamSlab_publish(slab, 3)) {
                var read = Bindings.StreamSlab_get(slab.asRef(), slice.asRef());
                if (!Arrays.equals(read.copy(), new byte[] {1, 2, 3})) throw new AssertionError();
                Bindings.StreamSlab_release(slab, slice);
            }
        }
        System.out.println("Java direct view, mutable copy, stale borrow and double close passed");
    }
}
