#!/usr/bin/env python3
"""Publish the source to `main`, the branch GitHub shows: one commit on top of what's there.

    python3 -I tools/publish_main.py ["what changed"]     after committing on `private`

`main` holds the source (from `private`, as below), the website (docs/), latest.json and the data
packs (star-panel-data*.bin). Installed copies read latest.json and fetch data from there, and GitHub
Pages serves docs/, so those stay as main has them. latest.json announces a version to every running
copy, so it's copied over only once that version's GitHub release exists: edit them in a worktree of main
(git worktree add target/site main) and commit there with the no-reply address.

From `private`: everything but preview pictures, voice samples and plans (OUT), and not its history.
Packages are on GitHub's Releases, not in the branch. Nothing is sent: look it over, then
`git push origin main`. It stops if a file holds the maker's email address, home folder or a key.
"""
import json, os, re, subprocess, sys, tempfile

NAME, EMAIL = 'Narack1735', '186209201+Narack1735@users.noreply.github.com'
OUT = re.compile(r'[^/]+\.png$|voice-samples/|docs/(?!images/)|.*__pycache__/')
# what main keeps of its own (the website and what installed copies fetch)
KEEP = re.compile(r'docs/|star-panel-data[^/]*\.bin$|stick-pictures\.bin$|latest\.json$')
here = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')

index = os.path.join(tempfile.mkdtemp(), 'index')
env = {**os.environ, 'GIT_INDEX_FILE': index}
for who in ('AUTHOR', 'COMMITTER'):
    env[f'GIT_{who}_NAME'], env[f'GIT_{who}_EMAIL'] = NAME, EMAIL

def git(*a, data=None):
    return subprocess.run(['git', '-C', here, *a], check=True, capture_output=True, env=env, input=data).stdout

def files(ref):
    out = {}
    for line in git('ls-tree', '-r', '-z', ref).decode().split('\0'):
        if line:
            meta, path = line.split('\t', 1)
            out[path] = meta.split()
    return out

# changes made on GitHub itself (its editor, a pull request) must be in `private` first, or this
# commit would quietly take them back out
subprocess.run(['git', '-C', here, 'fetch', '-q', 'origin', 'main'], env=env)
ahead = git('rev-list', 'refs/heads/main..refs/remotes/origin/main').split()
if ahead:
    sys.exit(f'GitHub has {len(ahead)} commit(s) on main that this PC hasn\'t: cherry-pick them into private, '
             'then git branch -f main origin/main, and run this again')
src = {p: m for p, m in files('refs/heads/private').items() if not OUT.match(p)}
ours = {p: m for p, m in files('refs/heads/main').items() if KEEP.match(p)}
tree = {**src, **ours}
git('read-tree', '--empty')
git('update-index', '--add', '--index-info', data=''.join(f'{m[0]} {m[2]}\t{p}\n' for p, m in sorted(tree.items())).encode())
new_tree = git('write-tree').decode().strip()

private = [os.path.expanduser('~').encode(), git('config', 'user.email').strip()]
bad = [p for p, m in tree.items() if m[1] == 'blob' and (lambda b: any(x in b for x in private) or re.search(rb'-----BEGIN [A-Z ]*PRIVATE KEY-----', b))(git('cat-file', 'blob', m[2]))]
if bad:
    sys.exit('not made, private details in: ' + ', '.join(bad))

parent = git('rev-parse', 'refs/heads/main').decode().strip()
if git('rev-parse', f'{parent}^{{tree}}').decode().strip() == new_tree:
    sys.exit('main is already up to date')
version = json.loads(git('show', 'refs/heads/private:latest.json'))['app']['version']
gone = sorted(set(files(parent)) - set(tree))
msg = f'Star-Panel {version}: ' + (sys.argv[1] if len(sys.argv) > 1 else 'source')
new = git('commit-tree', new_tree, '-p', parent, '-m', msg).decode().strip()
git('update-ref', 'refs/heads/main', new, parent)
print(f'main: {new[:7]}, {len(tree)} files ({len(src)} source, {len(ours)} website and data), Star-Panel {version}')
if gone:
    print('taken off main: ' + ', '.join(gone))
