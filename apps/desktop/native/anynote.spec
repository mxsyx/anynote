# The payload is already sealed; post-processing must not strip or rewrite it.
%global __os_install_post %{nil}
%global debug_package %{nil}
%global _build_id_links none

Name: anynote
Version: %{anynote_version}
Release: 1
Summary: Local-first personal notes
License: MIT
Source0: payload.tar
Requires: libwebkit2gtk-4.1.so.0()(64bit)
Requires: libvulkan.so.1()(64bit)

%description
Anynote is a native desktop application for local-first personal notes.

%prep
%setup -q -n payload

%install
mkdir -p "%{buildroot}"
cp -a . "%{buildroot}/"

%files
%defattr(-,root,root,-)
/usr/bin/anynote-desktop
/usr/lib/anynote
/usr/share/applications/app.anynote.desktop.desktop
/usr/share/mime/packages/app.anynote.desktop.xml
/usr/share/icons/hicolor/128x128/apps/anynote.png
