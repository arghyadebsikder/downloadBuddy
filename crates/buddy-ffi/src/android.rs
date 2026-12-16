//! `com.downloadbuddy.android.NativeTls.init(context)`: must run before the engine does HTTPS
//! through rustls-platform-verifier (torrent trackers), or it panics.
use jni::{errors::ThrowRuntimeExAndDefault, objects::JObject, EnvUnowned};

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_downloadbuddy_android_NativeTls_init<'local>(
    mut env: EnvUnowned<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
) {
    env.with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
        .resolve::<ThrowRuntimeExAndDefault>()
}
