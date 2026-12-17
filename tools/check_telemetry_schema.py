#!/usr/bin/env python3
"""Compare the telemetry schema built into a StarCitizen.exe with proto/telemetry.proto.

Usage: python3 -I tools/check_telemetry_schema.py [PTU|LIVE|path/to/StarCitizen.exe]
Default: PTU. Exit 0 = match (apart from the action RPCs we leave out on purpose), 1 = differences.
Needs the python3 protobuf package.
"""
import os, re, sys
from google.protobuf import descriptor_pb2 as d

GAME = os.path.expanduser("~/Games/star-citizen/drive_c/Program Files/Roberts Space Industries/StarCitizen")
PROTO = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "proto", "telemetry.proto")
# Left out of our proto on purpose: sc-netmon only reads.
OMITTED = re.compile(r"ListTriggerableActions|TriggerGameAction|TriggerableAction")
T = {1:'double',2:'float',3:'int64',4:'uint64',5:'int32',6:'fixed64',7:'fixed32',8:'bool',
     9:'string',12:'bytes',13:'uint32',15:'sfixed32',16:'sfixed64',17:'sint32',18:'sint64'}

def varint(b, i):
    r = sh = 0
    while True:
        x = b[i]; i += 1; r |= (x & 0x7f) << sh; sh += 7
        if x < 0x80: return r, i

def extract(exe):
    data = open(exe, "rb").read()
    pkg = b"\x12\x14sc.game.telemetry.v1"
    fds = []
    for m in re.finditer(re.escape(pkg), data):
        for back in range(3, 200):
            s = m.start() - back
            if data[s] == 0x0a and data[s+1] == back - 2 and data[s+2:m.start()].endswith(b".proto"):
                i = s
                try:
                    while True:
                        k, j = varint(data, i); f, wt = k >> 3, k & 7
                        if f < 1 or f > 12 or wt not in (0, 2): break
                        if wt == 0: _, j = varint(data, j)
                        else: l, j = varint(data, j); j += l
                        i = j
                except IndexError: pass
                fds.append(d.FileDescriptorProto.FromString(data[s:i]))
                break
    return fds

def from_exe(fds):
    out = set()
    def walk(ms, pre=""):
        for m in ms:
            n = pre + m.name
            for f in m.field:
                t = f.type_name.split(".")[-1] if f.type_name else T[f.type]
                out.add(f"{n}.{f.name} = {f.number} : {'repeated ' if f.label == 3 else ''}{t}")
            for e in m.enum_type:
                for v in e.value: out.add(f"enum {n}.{e.name}.{v.name} = {v.number}")
            walk(m.nested_type, n + ".")
    for fd in fds:
        walk(fd.message_type)
        for e in fd.enum_type:
            for v in e.value: out.add(f"enum {e.name}.{v.name} = {v.number}")
        for s in fd.service:
            for m in s.method: out.add(f"rpc {m.name}")
    return out

def from_proto(path):
    src = re.sub(r"//.*", "", open(path).read())
    out, stack = set(), []
    pat = r"(message|enum)\s+(\w+)\s*\{|\}|rpc\s+(\w+)|((?:repeated\s+|optional\s+)?)([\w.]+)\s+(\w+)\s*=\s*(\d+)\s*;|(\w+)\s*=\s*(-?\d+)\s*;"
    for tok in re.finditer(pat, src):
        g = tok.groups()
        n = ".".join(x[1] for x in stack)
        if g[0]: stack.append((g[0], g[1]))
        elif tok.group(0) == "}": stack and stack.pop()
        elif g[2]: out.add(f"rpc {g[2]}")
        elif g[5]: out.add(f"{n}.{g[5]} = {g[6]} : {'repeated ' if 'repeated' in g[3] else ''}{g[4].split('.')[-1]}")
        elif g[7]: out.add(f"enum {n}.{g[7]} = {g[8]}")
    return out

def main():
    arg = sys.argv[1] if len(sys.argv) > 1 else "PTU"
    exe = arg if arg.endswith(".exe") else os.path.join(GAME, arg, "Bin64", "StarCitizen.exe")
    fds = extract(exe)
    if not fds:
        print(f"no telemetry schema found in {exe}"); return 1
    exe_set, ours = from_exe(fds), from_proto(PROTO)
    added = sorted(x for x in exe_set - ours if not OMITTED.search(x))
    gone = sorted(ours - exe_set)
    print(f"{exe}\n  {', '.join(f.name for f in fds)}; {len(exe_set)} entries in game, {len(ours)} in ours")
    if not added and not gone:
        print("  MATCH: telemetry unchanged (action RPCs left out on purpose)"); return 0
    if added: print("  In the game, not in ours:"); [print("   +", x) for x in added]
    if gone: print("  In ours, not in the game (renumbered or retired):"); [print("   -", x) for x in gone]
    return 1

if __name__ == "__main__":
    sys.exit(main())
