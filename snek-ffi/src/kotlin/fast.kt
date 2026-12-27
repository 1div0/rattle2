// Compile-only declaration of Android's boot class. Do not package this file in the application.
package dalvik.annotation.optimization

@Retention(AnnotationRetention.BINARY)
@Target(AnnotationTarget.FUNCTION)
annotation class FastNative
