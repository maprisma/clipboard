#!/usr/bin/env python3
"""Build the Maprisma Clipboard AppImage: dist/Maprisma-Clipboard-<version>-x86_64.AppImage and its SHA-256.

Builds the release binaries with cargo, stages an AppDir with the standalone --window desktop entry,
icons, and AppRun, then packs it with the pinned appimagetool and runtime (no downloads while building):

    packaging/build-appimage.py [--tool <appimagetool>] [--runtime <runtime-x86_64>] [--skip-build]

The AppDir top (desktop entry, icon, .DirIcon, AppRun), appimagetool and the checksum are done by
packaging/appimage.py, a byte-identical copy of maprisma-kit-rs tools/appimage.py (never edit it here:
the kit's tools/check-appimage.py compares the copies, `--write` refreshes them); this script builds
the binaries and lays out usr/. The AppRun text stays here: it puts only usr/bin on PATH (no
XDG_DATA_DIRS), which the shared apprun() does not write.
"""
import argparse
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.dont_write_bytecode = True  # no packaging/__pycache__ from the import below
import appimage  # noqa: E402  (packaging/appimage.py)

APP_ID = 'io.github.ubruckhaus.CosmicMaprismaClipboard'
DESKTOP_ID = f'{APP_ID}.Window'
ICON_STEM = 'maprisma-clipboard'
DESKTOP = f'''[Desktop Entry]
Type=Application
Name=Maprisma Clipboard
Name[de]=Maprisma Clipboard
Name[fr]=Maprisma Clipboard
Name[es]=Maprisma Clipboard
Name[it]=Maprisma Clipboard
Name[pt]=Maprisma Clipboard
Name[nl]=Maprisma Clipboard
Name[pl]=Maprisma Clipboard
Comment=Fast, local Wayland clipboard manager with image previews, color swatches and pinning
Comment[de]=Schnelle, lokale Wayland-Zwischenablage mit Bildvorschau, Farbfeldern und Anheften
Comment[fr]=Gestionnaire de presse-papiers Wayland local et rapide avec aperçus d'images, nuanciers et épinglage
Comment[es]=Gestor de portapapeles Wayland rápido y local con vistas previas de imágenes, muestras de color y fijado
Comment[it]=Gestore degli appunti Wayland veloce e locale con anteprime immagini, campioni colore e fissaggio
Comment[pt]=Gestor de área de transferência Wayland rápido e local com pré-visualizações de imagens, amostras de cor e fixação
Comment[nl]=Snelle, lokale Wayland-klembordbeheerder met afbeeldingsvoorbeelden, kleurstaaltjes en vastzetten
Comment[pl]=Szybki, lokalny menedżer schowka Wayland z podglądem obrazów, próbkami kolorów i przypinaniem
Exec=maprisma-clipboard --window
Icon={ICON_STEM}
Terminal=false
Categories=Utility;
StartupWMClass={DESKTOP_ID}
'''

APPRUN = '''#!/bin/sh
here="$(dirname "$(readlink -f "$0")")"
export PATH="$here/usr/bin:$PATH"
if [ "$#" -eq 0 ]; then
    exec "$here/usr/bin/maprisma-clipboard" --window
fi
exec "$here/usr/bin/maprisma-clipboard" "$@"
'''


def version() -> str:
    return tomllib.loads((ROOT / 'Cargo.toml').read_text())['package']['version']


def install_file(src: Path, dst: Path, mode: int) -> None:
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(src, dst)
    dst.chmod(mode)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--tool', type=Path, help='appimagetool (default: the pinned, checked one)')
    parser.add_argument('--runtime', type=Path, help='type2 runtime (default: the pinned, checked one)')
    parser.add_argument('--skip-build', action='store_true')
    args = parser.parse_args()

    ver = version()
    try:
        tool, runtime = appimage.tools(args.tool, args.runtime)
    except appimage.AppImageError as error:
        sys.exit(f'Error: {error}')

    if not args.skip_build:
        subprocess.run(['cargo', 'build', '--release'], cwd=ROOT, check=True)

    release = ROOT / 'target/release'
    dist = ROOT / 'dist'
    dist.mkdir(exist_ok=True)
    out = dist / f'Maprisma-Clipboard-{ver}-x86_64.AppImage'

    with tempfile.TemporaryDirectory(prefix='appimage-usr-', dir=dist) as temp:
        usr = Path(temp) / 'usr'
        usr_bin = usr / 'bin'
        usr_share = usr / 'share'
        icons_dir = usr_share / 'icons/hicolor/scalable/apps'
        apps_dir = usr_share / 'applications'

        for name in ('maprisma-clipboard', 'maprisma-clipboard-tray'):
            install_file(release / name, usr_bin / name, 0o755)

        for icon in sorted((ROOT / 'data/icons').glob('*.svg')):
            install_file(icon, icons_dir / icon.name, 0o644)

        apps_dir.mkdir(parents=True, exist_ok=True)
        desktop = apps_dir / f'{DESKTOP_ID}.desktop'
        desktop.write_text(DESKTOP)
        try:
            digest = appimage.build(out=out, desktop=desktop, icon=icons_dir / f'{ICON_STEM}.svg',
                                    apprun=APPRUN, usr=usr, license_file=ROOT / 'LICENSE',
                                    tool=tool, runtime=runtime)
        except appimage.AppImageError as error:
            sys.exit(f'Error: {error}')

    print(f'\n{out}\nsha256 {digest}')


if __name__ == '__main__':
    main()
