use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use std::panic::{catch_unwind, AssertUnwindSafe};

// Called only from Nova's worker thread. JNI references stay local to the call.
#[no_mangle]
pub extern "system" fn Java_io_nova_music_Native_dispatch(
    mut env: JNIEnv,
    _class: JClass,
    input: JString,
) -> jstring {
    call(&mut env, input, nova_engine::dispatch)
}

#[no_mangle]
pub extern "system" fn Java_io_nova_music_Native_online(
    mut env: JNIEnv,
    _class: JClass,
    input: JString,
) -> jstring {
    call(&mut env, input, nova_online::dispatch)
}

fn call(env: &mut JNIEnv, input: JString, dispatch: fn(&str) -> String) -> jstring {
    let output = catch_unwind(AssertUnwindSafe(|| -> jni::errors::Result<_> {
        let json: String = env.get_string(&input)?.into();
        env.new_string(dispatch(&json))
    }));
    match output {
        Ok(Ok(result)) => result.into_raw(),
        _ => {
            let _ = env.throw_new("java/lang/IllegalStateException", "Music engine failed");
            std::ptr::null_mut()
        }
    }
}

// Never exposed to the WebView bridge. Only the native media transport
// can resolve a registered alias, and it never follows authenticated redirects.
#[no_mangle]
pub extern "system" fn Java_io_nova_music_Native_media(
    mut env: JNIEnv,
    _class: JClass,
    input: JString,
) -> jstring {
    call(&mut env, input, |s| {
        let Some((kind, alias)) = s.split_once('\n') else {
            return String::new();
        };
        match nova_online::resolve_media(alias, kind == "download") {
            Ok(Some((url, auth))) => format!("{url}\n{auth}"),
            _ => String::new(),
        }
    })
}

#[no_mangle]
pub extern "system" fn Java_io_nova_music_Native_googleGrant(
    mut env: JNIEnv,
    _class: JClass,
    input: JString,
) {
    let result = env.get_string(&input);
    if let Ok(value) = result {
        nova_online::accept_google(value.into());
    }
}
