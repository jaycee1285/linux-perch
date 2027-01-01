{ pkgs ? import <nixpkgs> {} }:
pkgs.mkShell {
  packages = with pkgs; [
    cargo rustc rustfmt clippy pkg-config patchelf python3
    labwc wtype wlrctl grim lswt alacritty libnotify glib dbus
  ];
  buildInputs = with pkgs; [ libxkbcommon wayland dbus ];
  PERCH_SHELL = "1";
}
