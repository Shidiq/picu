package id.picu.android.trial

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

@InvokeArg
class Text {
  lateinit var text: String
}

/** Called by `device.rs`. The token is encrypted with a key that never leaves the Android Keystore. */
@TauriPlugin
class DevicePlugin(private val activity: Activity) : Plugin(activity) {
  private val saved = activity.getSharedPreferences("token", Context.MODE_PRIVATE)

  private fun key(): SecretKey {
    val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    (store.getKey("picu-notion", null) as SecretKey?)?.let { return it }
    val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
    val spec = KeyGenParameterSpec.Builder("picu-notion", purposes)
      .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
      .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
      .setKeySize(256)
      .build()
    return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
      init(spec)
      generateKey()
    }
  }

  /** Only the kind of an error is reported, so that no message can carry the token. */
  private fun answer(invoke: Invoke, failure: String, work: () -> JSObject) {
    val result = try {
      work()
    } catch (e: Exception) {
      return invoke.reject("$failure (${e.javaClass.simpleName})")
    }
    invoke.resolve(result)
  }

  @Command
  fun token(invoke: Invoke) = answer(invoke, "Token Notion tidak terbaca") {
    val result = JSObject()
    saved.getString("notion", null)?.let {
      val (iv, text) = it.split(":").map { part -> Base64.decode(part, Base64.NO_WRAP) }
      val cipher = Cipher.getInstance("AES/GCM/NoPadding")
      cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, iv))
      result.put("token", String(cipher.doFinal(text)))
    }
    result
  }

  @Command
  fun save(invoke: Invoke) = answer(invoke, "Token tidak bisa disimpan") {
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(Cipher.ENCRYPT_MODE, key())
    val text = cipher.doFinal(invoke.parseArgs(Text::class.java).text.toByteArray())
    val parts = listOf(cipher.iv, text).joinToString(":") { Base64.encodeToString(it, Base64.NO_WRAP) }
    check(saved.edit().putString("notion", parts).commit())
    JSObject()
  }

  @Command
  fun forget(invoke: Invoke) = answer(invoke, "Token tidak bisa dihapus") {
    saved.edit().clear().commit()
    JSObject()
  }

  /** Opens the Notion app if it is there, and otherwise the browser. */
  @Command
  fun open(invoke: Invoke) = answer(invoke, "Tautan Notion tidak bisa dibuka") {
    val url = invoke.parseArgs(Text::class.java).text
    activity.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
    JSObject()
  }
}
