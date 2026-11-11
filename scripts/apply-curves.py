#!/usr/bin/env python3
"""Create Coolhub fan/pump curves in CoolerControl and assign them to the Kraken.

Needs a CoolerControl access token with write access, saved in
~/.config/coolhub/token (create it in CoolerControl: Settings -> Access -> Tokens).

Usage:  python3 scripts/apply-curves.py          # show the plan only
        python3 scripts/apply-curves.py --apply  # create and assign the curves
"""
import json
import sys
import urllib.error
import urllib.request
import uuid
from pathlib import Path

API = "http://127.0.0.1:11987"
TOKEN_FILE = Path.home() / ".config" / "coolhub" / "token"

# (liquid temp °C, duty %) — liquid temperature moves slowly, so curves stay calm.
PUMP_CURVE = [(20, 50), (30, 60), (35, 70), (40, 85), (45, 100)]
FAN_CURVE = [(20, 25), (30, 30), (34, 45), (38, 65), (42, 85), (46, 100)]


def call(method, path, body=None):
    token = TOKEN_FILE.read_text().strip()
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(API + path, data=data, method=method)
    req.add_header("Authorization", f"Bearer {token}")
    if data is not None:
        req.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(req, timeout=10) as resp:
            raw = resp.read()
            return json.loads(raw) if raw.strip() else None
    except urllib.error.HTTPError as e:
        sys.exit(f"{method} {path} failed: {e.code} {e.read().decode(errors='replace')}")


def main():
    apply = "--apply" in sys.argv
    if not TOKEN_FILE.exists():
        sys.exit(f"No token found. Save a CoolerControl write token to {TOKEN_FILE} first.")

    devices = call("GET", "/devices")["devices"]
    kraken = next((d for d in devices if "Kraken" in d["name"]), None)
    if kraken is None:
        sys.exit("Kraken not found in CoolerControl.")
    channels = kraken["info"]["channels"]
    temps = kraken["info"]["temps"]
    print(f"Kraken: {kraken['name']}  channels={list(channels)}  temps={list(temps)}")

    # Prefer the Kraken's liquid temperature; fall back to CPU temperature.
    liquid = next((n for n, t in temps.items() if "liquid" in (n + t["label"]).lower()), None)
    if liquid:
        source = {"temp_name": liquid, "device_uid": kraken["uid"]}
    else:
        cpu = next(d for d in devices if d["type"] == "CPU")
        source = {"temp_name": next(iter(cpu["info"]["temps"])), "device_uid": cpu["uid"]}
        print("No liquid sensor exposed; using CPU temperature instead.")
    print(f"Temperature source: {source['temp_name']}")

    function = {
        "uid": str(uuid.uuid4()),
        "name": "Coolhub Smooth",
        "f_type": "Standard",
        "duty_minimum": 2,
        "duty_maximum": 20,
        "step_size_min_decreasing": 0,
        "step_size_max_decreasing": 0,
        "threshold_hopping": True,
        "bypass_min_at_extremes": False,
        "deviance": 1.0,
        "only_downward": False,
        "response_delay": 3,
    }

    def graph(name, curve):
        return {
            "uid": str(uuid.uuid4()),
            "name": name,
            "p_type": "Graph",
            "function_uid": function["uid"],
            "speed_profile": [list(p) for p in curve],
            "temp_source": source,
            "member_profile_uids": [],
            "offset_profile": [],
        }

    plan = []
    if "pump" in channels:
        plan.append(("pump", graph("Coolhub Pump", PUMP_CURVE)))
    if "fan" in channels:
        plan.append(("fan", graph("Coolhub Radiator Fans", FAN_CURVE)))

    for channel, profile in plan:
        pts = ", ".join(f"{t}°C→{d}%" for t, d in profile["speed_profile"])
        print(f"  {channel:5} {profile['name']}: {pts}")

    if not apply:
        print("\nDry run. Re-run with --apply to create and assign these curves.")
        return

    call("POST", "/functions", function)
    for channel, profile in plan:
        call("POST", "/profiles", profile)
        call("PUT", f"/devices/{kraken['uid']}/settings/{channel}/profile",
             {"profile_uid": profile["uid"]})
        print(f"Applied {profile['name']} to Kraken {channel}.")
    print("Done. You can fine-tune these in CoolerControl or Coolhub.")


if __name__ == "__main__":
    main()
