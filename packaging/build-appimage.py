#!/usr/bin/env python3
"""Build the Maprisma Clipboard AppImage: dist/Maprisma-Clipboard-<version>-x86_64.AppImage and its SHA-256.

Builds the release binaries with cargo, stages an AppDir with the standalone --window desktop entry,
icons, and AppRun, then packs it with the pinned appimagetool and runtime (no downloads while building):

    packaging/build-appimage.py [--tool <appimagetool>] [--runtime <runtime-x86_64>] [--skip-build]
"""
import argparse
import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
APP_ID = 'io.github.ubruckhaus.CosmicMaprismaClipboard'
DESKTOP_ID = f'{APP_ID}.Window'
ICON_STEM = 'maprisma-clipboard'
TOOL = Path.home() / 'Applications/appimagetool-1.9.1-x86_64.AppImage'
TOOL_SHA = 'ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0'
RUNTIME = Path.home() / 'Applications/appimage-runtime-20251108-x86_64'
RUNTIME_SHA = '2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d'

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


def checked(path: Path, sha: str) -> Path:
    if not path.is_file():
        sys.exit(f'{path} is missing')
    if hashlib.sha256(path.read_bytes()).hexdigest() != sha:
        sys.exit(f'{path} is not the pinned file (SHA-256 differs)')
    return path


def version() -> str:
    return tomllib.loads((ROOT / 'Cargo.toml').read_text())['package']['version']


def install_file(src: Path, dst: Path, mode: int) -> None:
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(src, dst)
    dst.chmod(mode)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--tool', type=Path, default=TOOL)
    parser.add_argument('--runtime', type=Path, default=RUNTIME)
    parser.add_argument('--skip-build', action='store_true')
    args = parser.parse_args()

    ver = version()
    tool = checked(args.tool, TOOL_SHA) if args.tool == TOOL else args.tool
    runtime = checked(args.runtime, RUNTIME_SHA) if args.runtime == RUNTIME else args.runtime

    if not args.skip_build:
        subprocess.run(['cargo', 'build', '--release'], cwd=ROOT, check=True)

    release = ROOT / 'target/release'
    dist = ROOT / 'dist'
    dist.mkdir(exist_ok=True)
    out = dist / f'Maprisma-Clipboard-{ver}-x86_64.AppImage'

    with tempfile.TemporaryDirectory(prefix='appimage-', dir=dist) as temp:
        appdir = Path(temp) / 'MaprismaClipboard.AppDir'
        usr_bin = appdir / 'usr/bin'
        usr_share = appdir / 'usr/share'
        icons_dir = usr_share / 'icons/hicolor/scalable/apps'
        apps_dir = usr_share / 'applications'

        for name in ('maprisma-clipboard', 'maprisma-clipboard-tray'):
            install_file(release / name, usr_bin / name, 0o755)

        for icon in sorted((ROOT / 'data/icons').glob('*.svg')):
            install_file(icon, icons_dir / icon.name, 0o644)
        install_file(ROOT / 'LICENSE', usr_share / 'LICENSE', 0o644)

        apps_dir.mkdir(parents=True, exist_ok=True)
        (apps_dir / f'{DESKTOP_ID}.desktop').write_text(DESKTOP)
        (appdir / f'{DESKTOP_ID}.desktop').write_text(DESKTOP)
        shutil.copy2(ROOT / f'data/icons/{ICON_STEM}.svg', appdir / f'{ICON_STEM}.svg')
        (appdir / '.DirIcon').symlink_to(f'{ICON_STEM}.svg')

        apprun = appdir / 'AppRun'
        apprun.write_text(APPRUN)
        apprun.chmod(0o755)

        out.unlink(missing_ok=True)
        env = {**os.environ, 'ARCH': 'x86_64', 'APPIMAGE_EXTRACT_AND_RUN': '1'}
        subprocess.run([str(tool), '--runtime-file', str(runtime), str(appdir), str(out)],
                       env=env, check=True)

    digest = hashlib.sha256(out.read_bytes()).hexdigest()
    (dist / f'{out.name}.sha256').write_text(f'{digest}  {out.name}\n')
    print(f'\n{out}\nsha256 {digest}')


if __name__ == '__main__':
    main()
