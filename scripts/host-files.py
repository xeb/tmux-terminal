"""Fixed remote filesystem operations. Arguments are JSON; upload bytes use stdin.

Executed with python3 -c over SSH. No installation or daemon on the remote host.
"""
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import signal
import subprocess
from concurrent.futures import ThreadPoolExecutor


IGNORE_FILE_NAMES = {'.env', '.DS_Store', 'ring-status.json', 'lunches.json'}
IGNORE_FILE_PREFIXES = ('.env.', 'snap-', '.live-', '.refresh-', '.tmux-upload-')
IGNORE_FILE_SUFFIXES = (
    '.db', '.db-wal', '.db-shm', '.db-journal',
    '.sqlite', '.sqlite3', '.log', '.lock', '.pid', '.tmp', '.req',
)


def is_ignored_project_file(name):
    return (
        name in IGNORE_FILE_NAMES
        or name.startswith(IGNORE_FILE_PREFIXES)
        or name.endswith(IGNORE_FILE_SUFFIXES)
    )


def project_mtime(path, dir_mtime):
    best = 0
    saw_ignored = False
    for rel in ('.git/logs/HEAD', '.git/index'):
        try:
            best = max(best, int((path / rel).stat().st_mtime))
        except OSError:
            pass
    try:
        with os.scandir(path) as entries:
            for entry in entries:
                name = entry.name
                if name == '.git':
                    continue
                if is_ignored_project_file(name):
                    saw_ignored = True
                    continue
                try:
                    if entry.is_file(follow_symlinks=False):
                        best = max(best, int(entry.stat(follow_symlinks=False).st_mtime))
                except OSError:
                    pass
    except OSError:
        pass
    if best > 0:
        return best
    return 0 if saw_ignored else dir_mtime


def instruction_links(directory):
    root = Path(directory)
    if not (root / 'CLAUDE.md').exists():
        return
    for name in ('AGENTS.md', 'GEMINI.md'):
        try:
            os.symlink('./CLAUDE.md', root / name)
        except FileExistsError:
            pass


def run(op, data):
    if op == 'status':
        listing = subprocess.run(['tmux', 'list-windows', '-a', '-F', '#{session_name}:#{window_index}'], capture_output=True, timeout=3)
        if listing.returncode:
            raise ValueError(listing.stderr.decode(errors='replace').strip())
        def capture(target):
            result = subprocess.run(['tmux', 'capture-pane', '-p', '-t', target, '-S', '-200'], capture_output=True, timeout=3)
            return {'target': target, 'pane': result.stdout.decode(errors='replace')} if not result.returncode else None
        with ThreadPoolExecutor(max_workers=4) as workers:
            return [row for row in workers.map(capture, listing.stdout.decode().splitlines()) if row]
    if op == 'project':
        name = data['name']
        if not re.fullmatch(r'[A-Za-z0-9._][A-Za-z0-9._-]*', name) or name in ('.', '..'):
            raise ValueError('Invalid project name')
        directory = Path.home() / 'p' / name
        directory.mkdir(parents=True, exist_ok=True)
        instruction_links(directory)
        return {'path': str(directory.resolve(strict=True))}
    if op == 'links':
        instruction_links(data['path'])
        return {}
    if op == 'canonical':
        return {'path': str(Path(data['path']).resolve(strict=True))}
    if op == 'dirs':
        result = []
        root = Path.home() / 'p'
        if root.is_dir():
            for path in root.iterdir():
                if re.fullmatch(r'[A-Za-z0-9._][A-Za-z0-9._-]*', path.name) and path.is_dir():
                    try:
                        result.append({'name': path.name, 'mtime': project_mtime(path, int(path.stat().st_mtime))})
                    except OSError:
                        pass
        result.sort(key=lambda d: (-d['mtime'], d['name']))
        return {'dirs': result}
    if op == 'read':
        path = Path(data['path']).expanduser().resolve(strict=True)
        ext = path.suffix.lower().lstrip('.')
        allowed = ('jpg jpeg png gif webp bmp svg tiff tif' if data['image'] else 'json txt log csv xml yaml yml toml md ini cfg').split()
        if ext not in allowed or not path.is_file():
            raise ValueError('Not a supported file type')
        limit = 100 * 1024 * 1024 if data['image'] else 5 * 1024 * 1024
        with path.open('rb') as source:
            content = source.read(limit + 1)
        if len(content) > limit:
            raise ValueError('File too large')
        sys.stdout.buffer.write(content)
        return None
    if op == 'upload':
        directory = Path(data['dir']).resolve(strict=True)
        name = data['name']
        if not directory.is_dir() or Path(name).name != name or name in ('', '.', '..'):
            raise ValueError('Invalid upload destination')
        temporary = None
        try:
            with tempfile.NamedTemporaryFile(dir=directory, prefix='.tmux-upload-', delete=False) as output:
                temporary = Path(output.name)
                total = 0
                while True:
                    chunk = sys.stdin.buffer.read(1024 * 1024)
                    if not chunk:
                        break
                    total += len(chunk)
                    if total > 100 * 1024 * 1024:
                        raise ValueError('File too large')
                    output.write(chunk)
                output.flush()
                os.fsync(output.fileno())
            if total != data['size']:
                raise ValueError('Incomplete upload')
            path = Path(name)
            for n in range(10000):
                dest = directory / (name if not n else f'{path.stem}-{n}{path.suffix}')
                try:
                    os.link(temporary, dest)  # Atomic publication, never overwrites.
                    return {'success': True, 'path': str(dest), 'name': dest.name, 'size': total}
                except FileExistsError:
                    continue
            raise ValueError('No unused filename available')
        finally:
            if temporary is not None:
                temporary.unlink(missing_ok=True)
    if op == 'agy_artifacts':
        uuid_re = re.compile(r'^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$')
        lock_re = re.compile(r'presence/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\.lock$')

        def resolve_conv_from_pid(root_pid):
            if not root_pid:
                return None
            pids = [int(root_pid)]
            seen = {int(root_pid)}
            i = 0
            while i < len(pids) and len(pids) < 64:
                pid = pids[i]
                i += 1
                task_dir = Path(f'/proc/{pid}/task')
                found_proc = False
                if task_dir.is_dir():
                    found_proc = True
                    try:
                        for t in task_dir.iterdir():
                            try:
                                for tok in (t / 'children').read_text().split():
                                    c = int(tok)
                                    if c not in seen and len(pids) < 64:
                                        seen.add(c)
                                        pids.append(c)
                            except OSError:
                                pass
                    except OSError:
                        pass
                if not found_proc:
                    try:
                        out = subprocess.run(['pgrep', '-P', str(pid)], capture_output=True, text=True, timeout=2)
                        for tok in out.stdout.split():
                            c = int(tok)
                            if c not in seen and len(pids) < 64:
                                seen.add(c)
                                pids.append(c)
                    except Exception:
                        pass
            for pid in pids:
                fd_dir = Path(f'/proc/{pid}/fd')
                if fd_dir.is_dir():
                    try:
                        for fd in fd_dir.iterdir():
                            try:
                                m = lock_re.search(os.readlink(fd))
                                if m:
                                    return m.group(1)
                            except OSError:
                                pass
                    except OSError:
                        pass
                else:
                    try:
                        out = subprocess.run(['lsof', '-Fn', '-p', str(pid)], capture_output=True, text=True, timeout=2)
                        for line in out.stdout.splitlines():
                            if line.startswith('n'):
                                m = lock_re.search(line[1:])
                                if m:
                                    return m.group(1)
                    except Exception:
                        pass
            return None

        conv_id = resolve_conv_from_pid(data.get('pane_pid'))
        if not conv_id:
            fallback = data.get('conversation_id')
            if isinstance(fallback, str) and uuid_re.fullmatch(fallback):
                conv_id = fallback
        if not conv_id:
            return {'conversation_id': None, 'artifacts': []}

        brain_root = Path(os.environ.get('AGY_BRAIN_ROOT') or (Path.home() / '.gemini/antigravity-cli/brain'))
        conv_dir = brain_root / conv_id
        if not conv_dir.is_dir():
            return {'conversation_id': conv_id, 'artifacts': []}
        canonical_dir = conv_dir.resolve(strict=True)
        include_content = bool(data.get('include_content', True)) and not bool(data.get('only_summary', False))
        img_exts = {'png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'svg', 'tif', 'tiff'}
        txt_exts = {'txt', 'json', 'yaml', 'yml', 'toml', 'csv', 'log', 'html', 'xml', 'rs', 'py', 'ts', 'tsx', 'js', 'jsx', 'css', 'sh', 'sql'}
        home_str = str(Path.home())
        artifacts = []
        from datetime import datetime, timezone
        for entry in canonical_dir.iterdir():
            name = entry.name
            if name.startswith('.') or name == 'scratch' or name.endswith('.metadata.json') or '/' in name or '\\' in name:
                continue
            try:
                canon = entry.resolve(strict=True)
                canon.relative_to(canonical_dir)
                if not canon.is_file():
                    continue
                st = canon.stat()
            except Exception:
                continue
            ext = canon.suffix.lower().lstrip('.')
            sidecar_path = canonical_dir / f'{name}.metadata.json'
            sidecar = None
            if sidecar_path.is_file():
                try:
                    sidecar = json.loads(sidecar_path.read_text(encoding='utf-8'))
                except Exception:
                    sidecar = None
            if ext == 'md':
                kind = 'markdown'
            elif ext in img_exts:
                kind = 'image'
            elif sidecar is not None or ext in txt_exts:
                kind = 'text'
            else:
                continue
            mtime_iso = datetime.fromtimestamp(st.st_mtime, tz=timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')
            summary = sidecar.get('summary') if isinstance(sidecar, dict) else None
            updated_at = (sidecar.get('updatedAt') if isinstance(sidecar, dict) else None) or mtime_iso
            request_feedback = bool(sidecar.get('requestFeedback')) if isinstance(sidecar, dict) else False
            user_facing = bool(sidecar.get('userFacing')) if isinstance(sidecar, dict) else (kind in ('markdown', 'image'))
            content = None
            truncated = False
            if include_content and kind != 'image':
                if st.st_size <= 512 * 1024:
                    try:
                        content = canon.read_text(encoding='utf-8')
                    except Exception:
                        content = None
                elif st.st_size <= 2 * 1024 * 1024:
                    try:
                        raw = canon.read_bytes()[:512 * 1024]
                        content = raw.decode('utf-8', errors='ignore')
                        truncated = True
                    except Exception:
                        truncated = True
                else:
                    truncated = True
            canon_str = str(canon)
            disp_path = '~' + canon_str[len(home_str):] if canon_str.startswith(home_str + '/') else canon_str
            artifacts.append({
                'name': name,
                'kind': kind,
                'path': disp_path,
                'size_bytes': st.st_size,
                'summary': summary,
                'updated_at': updated_at,
                'request_feedback': request_feedback,
                'user_facing': user_facing,
                'content': content,
                'truncated': truncated,
            })
        return {'conversation_id': conv_id, 'artifacts': artifacts}
    raise ValueError('Unknown filesystem operation')


if __name__ == '__main__':
    def interrupted(signum, frame):
        raise InterruptedError('Transfer interrupted')
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGHUP, interrupted)
    try:
        result = run(sys.argv[1], json.loads(sys.argv[2]))
        if result is not None:
            print(json.dumps(result))
    except Exception as error:
        print(str(error), file=sys.stderr)
        sys.exit(1)
