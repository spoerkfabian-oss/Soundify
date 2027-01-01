# Package for Fedora out of the finished programs. The workflow calls:
# rpmbuild -bb --define "root <repository>" --define "build <number>" soundify.spec
Name:           soundify
Version:        0.1.%{build}
Release:        1
Summary:        Soundify wavetable synthesizer
License:        GPL-3.0-only
URL:            https://github.com/spoerkfabian-oss/Soundify
ExclusiveArch:  x86_64

# The windowing libraries are loaded while the program runs, so no tool finds them.
Requires:       libGL.so.1()(64bit)
Requires:       libEGL.so.1()(64bit)
Requires:       libX11.so.6()(64bit)
Requires:       libX11-xcb.so.1()(64bit)
Requires:       libxcb.so.1()(64bit)
Requires:       libXcursor.so.1()(64bit)
Requires:       libXi.so.6()(64bit)
Requires:       libxkbcommon.so.0()(64bit)
Requires:       libxkbcommon-x11.so.0()(64bit)

# The programs are finished: nothing to strip, and no debug package.
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
# The plugins are no libraries for others.
%global __provides_exclude_from ^/usr/lib/(vst3|clap)/.*$

%description
A wavetable synthesizer: a desktop app that updates itself, and a VST3 and CLAP plugin.

%install
app=%{root}/crates/soundify-app
install -D -m 755 -t %{buildroot}/usr/bin %{root}/target/release/soundify %{root}/target/release/soundify-cli
install -D -m 755 %{root}/target/bundled/Soundify.clap %{buildroot}/usr/lib/clap/Soundify.clap
install -D -m 755 %{root}/target/bundled/Soundify.vst3/Contents/x86_64-linux/Soundify.so %{buildroot}/usr/lib/vst3/Soundify.vst3/Contents/x86_64-linux/Soundify.so
install -D -m 644 $app/assets/soundify.desktop %{buildroot}/usr/share/applications/soundify.desktop
install -D -m 644 $app/assets/icon-256.png %{buildroot}/usr/share/icons/hicolor/256x256/apps/soundify.png
install -D -m 644 -t %{buildroot}/usr/share/licenses/soundify %{root}/LICENSE %{root}/THIRD-PARTY.txt
# The updater sees by this file which package it has to fetch.
install -d %{buildroot}/usr/share/soundify
echo rpm > %{buildroot}/usr/share/soundify/package

%files
/usr/bin/soundify
/usr/bin/soundify-cli
/usr/lib/clap/Soundify.clap
/usr/lib/vst3/Soundify.vst3
/usr/share/applications/soundify.desktop
/usr/share/icons/hicolor/256x256/apps/soundify.png
/usr/share/licenses/soundify
/usr/share/soundify
