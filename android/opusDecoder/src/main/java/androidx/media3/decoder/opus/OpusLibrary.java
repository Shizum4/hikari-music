/*
 * Copyright (C) 2016 The Android Open Source Project
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package androidx.media3.decoder.opus;

import androidx.annotation.Nullable;
import androidx.media3.common.C;
import androidx.media3.common.MediaLibraryInfo;
import androidx.media3.common.util.LibraryLoader;
import androidx.media3.common.util.UnstableApi;

@UnstableApi
public final class OpusLibrary {

  static {
    MediaLibraryInfo.registerModule("media3.decoder.opus");
  }

  private static final LibraryLoader LOADER =
      new LibraryLoader("opusV2JNI") {
        @Override
        protected void loadLibrary(String name) {
          System.loadLibrary(name);
        }
      };

  private static @C.CryptoType int cryptoType = C.CRYPTO_TYPE_UNSUPPORTED;

  private OpusLibrary() {}

  public static void setLibraries(@C.CryptoType int cryptoType, String... libraries) {
    OpusLibrary.cryptoType = cryptoType;
    LOADER.setLibraries(libraries);
  }

  public static boolean isAvailable() {
    return LOADER.isAvailable();
  }

  @Nullable
  public static String getVersion() {
    return isAvailable() ? opusGetVersion() : null;
  }

  public static boolean supportsCryptoType(@C.CryptoType int cryptoType) {
    return cryptoType == C.CRYPTO_TYPE_NONE
        || (cryptoType != C.CRYPTO_TYPE_UNSUPPORTED && cryptoType == OpusLibrary.cryptoType);
  }

  public static native String opusGetVersion();

  public static native boolean opusIsSecureDecodeSupported();
}
