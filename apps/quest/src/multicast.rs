//! A Wi-Fi multicast lock. Without one Android drops the multicast that mDNS rides on, so no Mac
//! advertising over Wi-Fi is seen (docs/ARCHITECTURE.md § Wi-Fi).

use jni::objects::{Global, JObject};
use jni::{JValue, jni_sig, jni_str};

use crate::usbnet::vm;

/// Held until dropped.
pub struct MulticastLock(Global<JObject<'static>>);

impl MulticastLock {
    pub fn acquire() -> jni::errors::Result<Self> {
        vm().attach_current_thread(|env| {
            // SAFETY: ndk-context holds a global reference to the Application for the process's
            // lifetime, and a JObject deletes nothing when dropped.
            let context =
                unsafe { JObject::from_raw(env, ndk_context::android_context().context().cast()) };
            let name = env.new_string("wifi")?;
            let wifi = env
                .call_method(
                    &context,
                    jni_str!("getSystemService"),
                    jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                    &[JValue::Object(&name)],
                )?
                .l()?;
            let tag = env.new_string("OpenLoop")?;
            let lock = env
                .call_method(
                    &wifi,
                    jni_str!("createMulticastLock"),
                    jni_sig!("(Ljava/lang/String;)Landroid/net/wifi/WifiManager$MulticastLock;"),
                    &[JValue::Object(&tag)],
                )?
                .l()?;
            // The global reference comes first: once acquired, the lock must have an owner whose
            // drop releases it.
            let lock = env.new_global_ref(lock)?;
            env.call_method(&lock, jni_str!("acquire"), jni_sig!("()V"), &[])?;
            Ok(Self(lock))
        })
    }
}

impl Drop for MulticastLock {
    fn drop(&mut self) {
        let _ = vm().attach_current_thread(|env| -> jni::errors::Result<()> {
            env.call_method(&self.0, jni_str!("release"), jni_sig!("()V"), &[])?;
            Ok(())
        });
    }
}
