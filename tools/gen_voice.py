#!/usr/bin/env python3
"""Generate Star-Panel's voice callouts with Piper (offline text-to-speech).

    <piper-venv>/bin/python tools/gen_voice.py <voice.onnx> [out_dir] [--samples] [--only=key,key]

The speech engine is kept installed in tools/piper/ (venv + voices/, git-ignored):
    tools/piper/venv/bin/python tools/gen_voice.py tools/piper/voices/en_GB-alba-medium.onnx --only=altitude

Writes one WAV per line (22.05 kHz mono 16-bit) to out_dir (default data/voice/alba/; each voice
has its own folder, data/voice/<voice>/, listed in src/alerts.rs VOICES), each run
through a light ship-intercom filter: band-limited, gently compressed, normalised. With
--samples it writes a single sample.wav of a few lines instead (for choosing a voice).

Needs: pip install piper-tts (in a venv) and a Piper voice model (.onnx + .onnx.json).
Only voices whose licence allows redistribution should be bundled (public domain, CC0, CC BY).
"""
import io, os, sys, wave
import numpy as np
from piper import PiperVoice, SynthesisConfig

# key -> what is said. Keys are what the program plays (data/voice/<voice>/<key>.wav).
LINES = {
    # threat
    "warning": "Warning.",
    "danger": "Danger.",
    "missile_lock": "Missile lock.",
    "missile_warning": "Incoming missile.",
    "radar_warning": "Radar warning.",
    "proximity": "Proximity alert.",
    "taking_hits": "Taking fire.",
    "shields_dropping": "Shields dropping.",
    "shields_down": "Shields down.",
    "front_shields_down": "Front shields down.",
    "rear_shields_down": "Rear shields down.",
    "left_shields_down": "Left shields down.",
    "right_shields_down": "Right shields down.",
    "top_shields_down": "Top shields down.",
    "bottom_shields_down": "Bottom shields down.",
    "hull_damage": "Hull damage.",
    "hull_critical": "Hull critical.",
    "altitude": "Terrain.",
    "check_altitude": "Check altitude.",
    # radar altitude callouts while descending (metres above the ground)
    "radar_500": "Five hundred.",
    "radar_400": "Four hundred.",
    "radar_300": "Three hundred.",
    "radar_200": "Two hundred.",
    "radar_100": "One hundred.",
    "radar_50": "Fifty.",
    "radar_20": "Twenty.",
    "radar_10": "Ten.",
    "radar_5": "Five.",
    "job_complete": "Job completed at refinery.",
    "health_critical": "Health critical.",
    "taking_damage": "Taking damage.",
    # life support
    "oxygen_low": "Oxygen low.",
    "oxygen_critical": "Oxygen critical.",
    "radiation_detected": "Radiation detected.",
    # navigation
    "quantum_ready": "Quantum drive ready.",
    "quantum_aligning": "Aligning for quantum.",
    "arriving": "Arriving.",
    "entering_armistice": "Entering armistice zone.",
    "leaving_armistice": "Leaving armistice zone.",
    "jurisdiction_change": "Entering new jurisdiction.",
    "clearance_requested": "Clearance requested.",
    "changing_configuration": "Changing vehicle configuration.",
    "please_confirm": "Please confirm.",
    # contracts and law
    "contract_10min": "Contract expires in ten minutes.",
    "contract_2min": "Two minutes remaining on contract.",
    "contract_objective": "Objective updated.",
    "crime_stat_increased": "Crime stat increased.",
    "crime_stat_cleared": "Crime stat cleared.",
    # system
    "telemetry_connected": "Telemetry connected.",
    # reading the refinery terminal, asked for by voice or a deck key
    "order_read": "Refinery order read.",
    "order_check": "Order read. Please check it.",
    "order_none": "No refinery order found.",
}
SAMPLES = ["missile_lock", "quantum_ready", "oxygen_critical", "entering_armistice", "rear_shields_down"]


def intercom(x, rate):
    """Ship intercom: 250 Hz - 5 kHz band, gentle compression, peak at 40% of full scale
    (-8 dBFS: the earlier -2 dBFS with stronger compression came through distorted)."""
    x = x.astype(np.float64) / 32768.0
    n = len(x)
    spec = np.fft.rfft(x, n * 2)
    f = np.fft.rfftfreq(n * 2, 1.0 / rate)
    band = (1 / np.sqrt(1 + (250 / np.maximum(f, 1)) ** 4)) * (1 / np.sqrt(1 + (f / 5000) ** 4))
    presence = 1 + 0.35 * np.exp(-((f - 2500) / 900) ** 2)   # a little radio "bite"
    y = np.fft.irfft(spec * band * presence)[:n]
    y = np.tanh(y * 1.3) / np.tanh(1.3)                      # gentle compression (less saturation)
    # trim leading and trailing silence, keep 30 ms
    a = np.where(np.abs(y) > 0.02)[0]
    if len(a):
        pad = int(0.03 * rate)
        y = y[max(0, a[0] - pad): a[-1] + pad]
    y = y / max(1e-6, np.max(np.abs(y))) * 10 ** (-2 / 20) * 0.4   # 60% quieter than before
    fade = int(0.006 * rate)
    if len(y) > 2 * fade:
        ramp = np.linspace(0, 1, fade)
        y[:fade] *= ramp
        y[-fade:] *= ramp[::-1]
    return (y * 32767).astype(np.int16)


def speak(voice, text, cfg):
    buf = io.BytesIO()
    with wave.open(buf, "wb") as w:
        voice.synthesize_wav(text, w, syn_config=cfg)
    buf.seek(0)
    with wave.open(buf, "rb") as r:
        rate = r.getframerate()
        pcm = np.frombuffer(r.readframes(r.getnframes()), dtype=np.int16)
    return intercom(pcm, rate), rate


def write(path, pcm, rate):
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(pcm.tobytes())


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    model = args[0]
    out = args[1] if len(args) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "data", "voice", "alba")
    voice = PiperVoice.load(model)
    cfg = SynthesisConfig(length_scale=0.95, noise_scale=0.5, noise_w_scale=0.6)  # a touch brisk, steady
    if "--samples" in sys.argv:
        parts, rate = [], None
        for key in SAMPLES:
            pcm, rate = speak(voice, LINES[key], cfg)
            parts += [pcm, np.zeros(int(0.45 * rate), dtype=np.int16)]
        os.makedirs(out, exist_ok=True)
        write(os.path.join(out, "sample.wav"), np.concatenate(parts), rate)
        print("wrote", os.path.join(out, "sample.wav"))
        return
    os.makedirs(out, exist_ok=True)
    only = next((a.split("=", 1)[1].split(",") for a in sys.argv if a.startswith("--only=")), None)
    lines = {k: v for k, v in LINES.items() if only is None or k in only}
    total = 0
    for key, text in lines.items():
        pcm, rate = speak(voice, text, cfg)
        write(os.path.join(out, f"{key}.wav"), pcm, rate)
        total += pcm.nbytes
    print(f"wrote {len(lines)} lines to {os.path.normpath(out)} ({total / 1e6:.1f} MB)")


if __name__ == "__main__":
    main()
