# Окружение кросс-сборки под Android (NDK r25+, API 23). Использование: . scripts/station1/env-android.sh
. "$HOME/.cargo/env"
: "${ANDROID_NDK_HOME:=$HOME/Library/Android/sdk/ndk/25.1.8937393}"
case "$(uname -s)" in Darwin) HOSTTAG=darwin-x86_64;; *) HOSTTAG=linux-x86_64;; esac
TC="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$HOSTTAG"
export ANDROID_NDK_HOME ANDROID_NDK_ROOT="$ANDROID_NDK_HOME" PATH="$TC/bin:$PATH"
export ANDROID_PLATFORM=android-23 LIBOPUS_ANDROID_PLATFORM=android-23 CMAKE_GENERATOR=Ninja
export CC_aarch64_linux_android="$TC/bin/aarch64-linux-android23-clang" AR_aarch64_linux_android="$TC/bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TC/bin/aarch64-linux-android23-clang"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}"
