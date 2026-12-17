#!/usr/bin/env python3
"""How well voice control understands speech: makes test recordings with Piper and scores them.

    tools/piper/venv/bin/python tools/dev/voice_bench.py make     recordings (target/voice), once
    tools/piper/venv/bin/python tools/dev/voice_bench.py [binary]  score target/release/star-panel

`clear`: every phrase of the built-in list. `sentences`: things that aren't commands, some beginning
like one. `stream_*`: what a microphone really gives: one long recording with a command every few
seconds, in a quiet room, with two people talking (10 dB under you), and with them louder (5 dB).
Uses settings of its own with key pressing off. No sound is played.
"""
import glob, json, os, re, subprocess, sys, wave
import numpy as np
here = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..'))
D = os.path.join(here, 'target', 'voice', '')
BIN = os.path.join(here, 'target', 'release', 'star-panel')
CHAT = ["I think the gear is down, can you check the lights on your side?", "Open the doors please, I am at the cargo bay.", "Power to the people. Shields are fine, weapons are fine.", "We should request landing clearance at Port Tressler before we go to quantum.", "Come here, put her bags over there and let us go.", "Did you see the game last night? The second half was terrible.", "The commuter train was late again, so I missed the meeting.", "He turned left at the station and drove for an hour."]
WAKE = ["My computer crashed again last night, I had to restart the game.", "Did you buy a new computer for the ship?", "Computer games are more fun when the lights are off and the doors are closed.", "He said computer and then he went on about his landing gear for an hour."]
NEAR = ["what time is it", "play some music", "lower the volume", "turn the music off", "change gear ratio", "lights are too bright", "what is the power level", "shut the window", "close the program", "land at Port Tressler", "where are the doors", "fire the engines at the gear", "are the engines on", "did you reload your weapon", "the next hostile is far away", "cut the cake please", "fold the laundry", "turn on the radio", "engines are too loud", "weapons are illegal here",
        # these begin with a whole command
        "lights on your side are broken", "gear down is what he said", "open the doors to heaven", "power to shields is not what I need", "launch decoy sounds like a band", "reload the page please", "next hostile takeover is on Monday", "engines on fire again", "shields off the table", "main target audience is students", "clear target for next year", "scan mode is missing in my printer", "request landing page changes", "combat mode music is great", "holster weapon safety rules are strict", "crouch behind the sofa", "primary weapon of choice is sarcasm", "salvage mode of operation", "mining mode of transport", "panic at the disco"]

def phrases():
    for l in subprocess.run([BIN, '--voice-list'], capture_output=True, text=True).stdout.splitlines():
        g, name, a, p = l.split('\t')
        for q in p.split(' / '):
            yield name, q

def read(p):
    with wave.open(p) as w:
        return np.frombuffer(w.readframes(w.getnframes()), '<i2').astype(float)

def make():
    from piper import PiperVoice, SynthesisConfig
    v = PiperVoice.load(os.path.join(here, 'tools', 'piper', 'voices', 'en_GB-alba-medium.onnx'))
    rng = np.random.default_rng(1)
    def say(t, slow=1.0):
        a = np.concatenate([c.audio_int16_array for c in v.synthesize(t, SynthesisConfig(length_scale=slow))]).astype(float)
        r = v.config.sample_rate; n = int(len(a) * 16000 / r)
        return np.interp(np.arange(n) * r / 16000, np.arange(len(a)), np.convolve(a, np.ones(2) / 2, 'same'))
    def save(name, a, noise=20):
        a = np.concatenate([np.zeros(8000), a, np.zeros(8000)]); a = a + rng.normal(0, noise, len(a))
        with wave.open(D + name + '.wav', 'wb') as w:
            w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000); w.writeframes(a.clip(-32767, 32767).astype('<i2').tobytes())
    os.makedirs(D, exist_ok=True)
    cmds = []
    for k, (name, q) in enumerate(phrases()):
        a = say('Computer, ' + q + '.', [1, .9, 1.1][k % 3]); save(f'clear_{k:03d}~{name}~{q}', a, [20, 120][k % 2]); cmds.append((name, a))
    for k, t in enumerate(WAKE + ['Computer, ' + n + '.' for n in NEAR]):
        save(f'sent_{k:02d}~~{t[:60]}', say(t))
    chat = [say(t) for t in CHAT]
    loud = lambda a: np.sqrt((a[abs(a) > 200] ** 2).mean())
    level = np.mean([loud(a) for _, a in cmds[:30]])
    for tag, snr, talk in (('quiet', 35, False), ('voices', 10, True), ('loud', 5, True)):
        out, marks, pos = [], [], 0
        for name, a in cmds[::3]:
            g = np.zeros(int(16000 * rng.uniform(4, 7))); out += [g, a]; marks.append((name, (pos + len(g)) / 16000, (pos + len(g) + len(a)) / 16000)); pos += len(g) + len(a)
        x = np.concatenate(out + [np.zeros(16000 * 8)]); n = len(x)
        if talk:
            z = sum(np.roll(np.resize(np.concatenate([chat[i] for i in rng.permutation(len(chat))]), n), int(rng.integers(0, n))) for _ in range(2))
            r = np.cumsum(rng.normal(0, 1, n)); r -= np.convolve(r, np.ones(400) / 400, 'same'); z = z / z.std() * .8 + r / r.std() * .6   # and an engine's rumble
        else:
            z = rng.normal(0, 1, n)
        m = (x / level * 3000 + z / z.std() * 3000 / 10 ** (snr / 20)).clip(-32767, 32767).astype('<i2')
        with wave.open(D + f'stream_{tag}.wav', 'wb') as w:
            w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000); w.writeframes(m.tobytes())
        json.dump(marks, open(D + f'stream_{tag}.json', 'w'))
    print(len(cmds), 'commands,', len(WAKE) + len(NEAR), 'sentences, 3 streams of', round(n / 16000 / 60, 1), 'min')

def run(b, files):
    os.makedirs(D + 'cfg/star-panel', exist_ok=True)
    json.dump({'press': False, 'on': True, 'list': 1}, open(D + 'cfg/star-panel/voice.json', 'w')) if not os.path.exists(D + 'cfg/star-panel/voice.json') else None
    env = dict(os.environ, XDG_CONFIG_HOME=D + 'cfg', SC_VOICE_TIMES='1')
    return subprocess.run([b, '--voice-test', *files], env=env, capture_output=True, text=True).stdout.splitlines()

def score(b, names):
    def events(lines):   # -> per file: [(time, what)]
        out, cur = {}, []
        for l in lines:
            if l.startswith('@'):
                t, w = l[1:].split('\t'); cur += [(float(t), w)] if w in names else []
            elif '\t' in l:
                out[l.split('\t')[0]] = (cur, l.split('[')[-1].rstrip(']')); cur = []
        return out
    r = events(run(b, sorted(glob.glob(D + 'clear_*.wav')))); miss = [k.split('~')[2] for k, (e, _) in r.items() if [w for _, w in e] != [k.split('~')[1]]]
    print(f'clear      right {len(r) - len(miss)}/{len(r)}', miss[:6])
    r = events(run(b, sorted(glob.glob(D + 'sent_*.wav')))); bad = [(k.split('~')[2].replace('Computer, ', ''), [w for _, w in e]) for k, (e, _) in r.items() if e]
    print(f'sentences  set off a command: {len(bad)}/{len(r)}', bad[:9])
    for t in ('quiet', 'voices', 'loud'):
        (ev, load), = events(run(b, [D + f'stream_{t}.wav'])).values()
        ok, wrong, used = 0, [], set(); marks = json.load(open(D + f'stream_{t}.json'))
        for name, a, z in marks:
            h = [i for i, e in enumerate(ev) if a <= e[0] <= z + 3.5 and i not in used]; used |= set(h)
            ok += any(ev[i][1] == name for i in h); wrong += [(name, ev[i][1]) for i in h if ev[i][1] != name]
        print(f'{t:10} right {ok}/{len(marks)}  wrong {len(wrong)}  from chatter {len(ev) - len(used)}  load {load}', wrong[:5])

if sys.argv[1:] == ['make']:
    make()
else:
    score(os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else BIN, {n for n, _ in phrases()})
