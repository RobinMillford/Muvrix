#!/usr/bin/env bash
# ==============================================================================
# Muvrix macOS App Bundle Packaging Script (Phase 1.3)
# Assembles Muvrix.app bundle for macOS (Apple Silicon ARM64 / Intel x86_64).
# ==============================================================================
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
DIST_DIR="$REPO_ROOT/target/dist"
APP_BUNDLE="$DIST_DIR/Muvrix.app"

echo "=== Muvrix macOS Packaging Pipeline ==="
echo "Repository Root: $REPO_ROOT"
echo "Target App Bundle: $APP_BUNDLE"

# 1. Build release binary
echo "Building release binary..."
cd "$REPO_ROOT"
cargo build --release --bin muvrix-ui

# 2. Stage .app directory structure
rm -rf "$APP_BUNDLE"
mkdir -p "$APP_BUNDLE/Contents/MacOS"
mkdir -p "$APP_BUNDLE/Contents/Frameworks"
mkdir -p "$APP_BUNDLE/Contents/Resources/assets"

# 3. Copy executable
cp "$REPO_ROOT/target/release/muvrix-ui" "$APP_BUNDLE/Contents/MacOS/muvrix"

# 4. Locate and recursively bundle libmpv + non-system dylibs
MPV_DYLIB=""
if [ -f "/opt/homebrew/lib/libmpv.2.dylib" ]; then
    MPV_DYLIB="/opt/homebrew/lib/libmpv.2.dylib"
elif [ -f "/usr/local/lib/libmpv.2.dylib" ]; then
    MPV_DYLIB="/usr/local/lib/libmpv.2.dylib"
elif [ -n "${MPV_LIB_DIR:-}" ] && [ -f "$MPV_LIB_DIR/libmpv.2.dylib" ]; then
    MPV_DYLIB="$MPV_LIB_DIR/libmpv.2.dylib"
fi

bundle_dylib_deps() {
    local target="$1"
    local frameworks_dir="$APP_BUNDLE/Contents/Frameworks"
    local deps
    deps=$(otool -L "$target" | tail -n +2 | awk '{print $1}')
    for dep in $deps; do
        case "$dep" in
            /System/Library/*|/usr/lib/*|@executable_path/*|@loader_path/*|@rpath/*)
                continue
                ;;
        esac
        [ -f "$dep" ] || continue
        local base
        base=$(basename "$dep")
        local dest="$frameworks_dir/$base"
        if [ ! -f "$dest" ]; then
            cp -L "$dep" "$dest"
            chmod 644 "$dest"
            install_name_tool -id "@loader_path/$base" "$dest" || true
            bundle_dylib_deps "$dest"
        fi
        if [ "$target" = "$APP_BUNDLE/Contents/MacOS/muvrix" ]; then
            install_name_tool -change "$dep" "@executable_path/../Frameworks/$base" "$target" || true
        else
            install_name_tool -change "$dep" "@loader_path/$base" "$target" || true
        fi
    done
}

if [ -n "$MPV_DYLIB" ]; then
    echo "Bundling libmpv dylib closure from $MPV_DYLIB..."
    cp -L "$MPV_DYLIB" "$APP_BUNDLE/Contents/Frameworks/libmpv.2.dylib"
    chmod 644 "$APP_BUNDLE/Contents/Frameworks/libmpv.2.dylib"
    install_name_tool -id "@rpath/libmpv.2.dylib" "$APP_BUNDLE/Contents/Frameworks/libmpv.2.dylib" || true
    install_name_tool -change "$MPV_DYLIB" "@rpath/libmpv.2.dylib" "$APP_BUNDLE/Contents/MacOS/muvrix" || true
    install_name_tool -add_rpath "@executable_path/../Frameworks" "$APP_BUNDLE/Contents/MacOS/muvrix" || true
    bundle_dylib_deps "$APP_BUNDLE/Contents/MacOS/muvrix"
    bundle_dylib_deps "$APP_BUNDLE/Contents/Frameworks/libmpv.2.dylib"
else
    echo "Warning: libmpv.2.dylib not found in standard paths; relying on host dyld search."
fi

# 5. Copy shaders and assets
cp -r "$REPO_ROOT/assets/shaders" "$APP_BUNDLE/Contents/Resources/assets/"
cp "$REPO_ROOT/assets/branding/muvrix.icns" "$APP_BUNDLE/Contents/Resources/Muvrix.icns"

# 6. Create Info.plist
cat << 'EOF' > "$APP_BUNDLE/Contents/Info.plist"
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>muvrix</string>
    <key>CFBundleIconFile</key>
    <string>Muvrix</string>
    <key>CFBundleIdentifier</key>
    <string>org.muvrix.Muvrix</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Muvrix</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>0.1.2</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
</dict>
</plist>
EOF

# 7. Copy licenses and notices
cp "$REPO_ROOT/LICENSE" "$APP_BUNDLE/Contents/Resources/"
cp "$REPO_ROOT/THIRD-PARTY-NOTICES.md" "$APP_BUNDLE/Contents/Resources/"

# 8. Ad-hoc sign bundle after install_name_tool rewrites (required on Apple Silicon)
if command -v codesign >/dev/null 2>&1; then
    codesign --force --deep --sign - "$APP_BUNDLE" || true
fi

# 9. Package portable tarball for curl/release distribution
VERSION=$(awk -F'"' '/^version =/{print $2; exit}' "$REPO_ROOT/Cargo.toml")
ARCH=$(uname -m)
ARCHIVE_NAME="Muvrix-${VERSION}-macos-${ARCH}.tar.gz"
tar -C "$DIST_DIR" -czf "$DIST_DIR/$ARCHIVE_NAME" "Muvrix.app"

echo "macOS App Bundle staged successfully at: $APP_BUNDLE"
echo "macOS release archive created at: $DIST_DIR/$ARCHIVE_NAME"
