package dev.gpui.mobile;

import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import java.nio.ByteBuffer;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import java.security.SecureRandom;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/** The cache encryption key is wrapped by a non-exportable Android Keystore key. */
final class DeviceKey {
    private static final String ALIAS = "pwq.reader.v1";
    private static final String STORE = "AndroidKeyStore";

    // Never replace a key whose wrapped ciphertext has become unreadable.
    static synchronized byte[] load(Context context) {
        try {
            SharedPreferences prefs = context.getSharedPreferences(ALIAS, Context.MODE_PRIVATE);
            String wrapped = prefs.getString("wrapped", null);
            KeyStore keys = KeyStore.getInstance(STORE);
            keys.load(null);
            SecretKey key = (SecretKey) keys.getKey(ALIAS, null);
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            if (wrapped != null) {
                byte[] bytes = Base64.decode(wrapped, Base64.NO_WRAP);
                if (key == null || bytes.length != 12 + 32 + 16) return null;
                cipher.init(Cipher.DECRYPT_MODE, key, new GCMParameterSpec(128, bytes, 0, 12));
                return cipher.doFinal(bytes, 12, bytes.length - 12);
            }
            if (key == null) {
                KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE);
                generator.init(new KeyGenParameterSpec.Builder(ALIAS,
                        KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                        .setKeySize(256).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build());
                key = generator.generateKey();
            }
            byte[] plain = new byte[32];
            new SecureRandom().nextBytes(plain);
            cipher.init(Cipher.ENCRYPT_MODE, key);
            byte[] nonce = cipher.getIV();
            if (nonce.length != 12) return null;
            byte[] bytes = ByteBuffer.allocate(12 + 32 + 16).put(nonce).put(cipher.doFinal(plain)).array();
            return prefs.edit().putString("wrapped", Base64.encodeToString(bytes, Base64.NO_WRAP))
                    .commit() ? plain : null;
        } catch (GeneralSecurityException | java.io.IOException | RuntimeException failure) {
            return null;
        }
    }
}
