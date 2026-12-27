// Lets `measure.mjs` ask ffi/copies.c, which has to be preloaded, how many copies of at least a payload's length were made.
#include <node_api.h>
#include <stddef.h>

void copies_reset(size_t length);
int copies_of(int is_ours);

static napi_value reset(napi_env env, napi_callback_info info) {
	size_t count = 1;
	napi_value it;
	uint32_t length;
	if (napi_get_cb_info(env, info, &count, &it, NULL, NULL) != napi_ok || napi_get_value_uint32(env, it, &length) != napi_ok) return NULL;
	copies_reset(length);
	return NULL;
}

// Whoever made them.
static napi_value count(napi_env env, napi_callback_info info) {
	(void)info;
	napi_value it;
	return napi_create_int32(env, copies_of(0) + copies_of(1), &it) == napi_ok ? it : NULL;
}

NAPI_MODULE_INIT() {
	napi_value it;
	if (napi_create_function(env, "reset", NAPI_AUTO_LENGTH, reset, NULL, &it) != napi_ok) return NULL;
	if (napi_set_named_property(env, exports, "reset", it) != napi_ok) return NULL;
	if (napi_create_function(env, "count", NAPI_AUTO_LENGTH, count, NULL, &it) != napi_ok) return NULL;
	if (napi_set_named_property(env, exports, "count", it) != napi_ok) return NULL;
	return exports;
}
