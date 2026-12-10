Name: ferrumterm
Version: %{_version}
Release: 1%{?dist}
Summary: Fast, modern cross-platform terminal emulator in Rust
License: MIT
URL: https://github.com/lollorenzo2002/ferrumterm
Source0: %{name}-%{version}.tar.gz
BuildRequires: rust cargo
BuildRequires: desktop-file-utils

%description
FerrumTerm is a fast, modern, cross-platform terminal emulator built in Rust.
It combines a native GUI with SSH, Telnet, serial, and tmux connectivity,
tabbed sessions, split panes, workspaces, and secure secret storage.

%prep
%setup -q

%build
cargo build --release --offline

%install
rm -rf %{buildroot}
install -d %{buildroot}%{_bindir}
install -m 0755 target/release/ferrumterm %{buildroot}%{_bindir}/ferrumterm
install -d %{buildroot}%{_datadir}/applications
install -m 0644 packaging/debian/usr/share/applications/ferrumterm.desktop %{buildroot}%{_datadir}/applications/
install -d %{buildroot}%{_datadir}/icons/hicolor/256x256/apps
install -m 0644 packaging/debian/usr/share/icons/hicolor/256x256/apps/ferrumterm.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/
install -d %{buildroot}%{_mandir}/man1
install -m 0644 packaging/debian/usr/share/man/man1/ferrumterm.1.gz %{buildroot}%{_mandir}/man1/

%post
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database %{_datadir}/applications || :
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q %{_datadir}/icons/hicolor || :
fi

%postun
if [ "$1" -eq 0 ]; then
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database %{_datadir}/applications || :
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -q %{_datadir}/icons/hicolor || :
    fi
fi

%files
%{_bindir}/ferrumterm
%{_datadir}/applications/ferrumterm.desktop
%{_datadir}/icons/hicolor/256x256/apps/ferrumterm.png
%{_mandir}/man1/ferrumterm.1.gz*

%changelog
* Thu Dec 03 2026 FerrumTerm DevOps <devops@ferrumterm.local> 0.1.0-1
- Initial RPM packaging
