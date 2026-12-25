#!/bin/sh
# Builds the Mac's Bluetooth side of the measurements, in target/.
set -e
cd "$(dirname "$0")"
app=target/AuraboxLink.app
mkdir -p $app/Contents/MacOS
swiftc -O link.swift -o $app/Contents/MacOS/AuraboxLink
cat > $app/Contents/Info.plist <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
    <key>CFBundleIdentifier</key><string>fr.nqnt.aurabox.link</string>
    <key>CFBundleName</key><string>AuraboxLink</string>
    <key>CFBundleExecutable</key><string>AuraboxLink</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>LSUIElement</key><true/>
    <key>NSBluetoothAlwaysUsageDescription</key><string>To measure the sound of the AuraBox speaker.</string>
</dict></plist>
PLIST
codesign --force --sign - $app
