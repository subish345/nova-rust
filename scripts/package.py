"""Package a native Linux or Windows release from the repository root."""
from pathlib import Path
import os
import shutil
import sys
import tarfile
import zipfile

windows = sys.platform == 'win32'
platform = 'Windows' if windows else 'Linux'
suffix = '.exe' if windows else ''
target = Path(os.environ.get('CARGO_TARGET_DIR', 'target')) / 'release'
output = Path('out')
output.mkdir(exist_ok=True)
folder = Path('target') / ('Nova-' + platform)
folder.mkdir(exist_ok=True, parents=True)
for src, dest in [('nova', 'Nova'), ('nova-party-server', 'Nova-Server')]:
    shutil.copy2(target / (src + suffix), folder / (dest + suffix))
for doc in ['LICENSE', 'THIRD-PARTY.md','docs/online.md','docs/release.md']:
    shutil.copy2(doc,folder)
shutil.copytree('docs/licenses',folder/'licenses',dirs_exist_ok=True)
shutil.copy2('crates/party-server/README.md',folder/'Listen-Together.md')
if windows:
    home = Path(os.getenv('CARGO_HOME', Path.home()/'.cargo'))
    loader = next((home/'registry/src').glob('*/webview2-com-sys-*/x64/WebView2Loader.dll'))
    shutil.copy2(loader,folder)
    with zipfile.ZipFile(output/'Nova-Windows-x64.zip','w',zipfile.ZIP_DEFLATED) as z:
        for f in folder.rglob('*'):
            if f.is_file():
                z.write(f, f.relative_to(folder.parent))
else:
    with tarfile.open(output/'Nova-Linux-x64.tar.gz','w:gz') as z:
        z.add(folder,arcname=folder.name)
