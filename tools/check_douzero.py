#!/usr/bin/env python3
"""Check the game's Rust DouZero port against the original Python code.

Needs torch and numpy, a checkout of https://github.com/kwai/DouZero and the
ADP checkpoints. Positions come from the ignored Rust test:

    DOUZERO_DUMP=positions.json cargo test --release --test douzero -- --ignored
    python3 tools/check_douzero.py <DouZero checkout> <ckpt dir> positions.json
"""

import json
import sys
from types import SimpleNamespace

import torch

import importlib.util  # noqa: E402

sys.path.insert(0, sys.argv[1])
from douzero.env.env import get_obs  # noqa: E402

# Load models.py by path: the douzero.dmc package imports its training stack.
spec = importlib.util.spec_from_file_location("douzero_models", f"{sys.argv[1]}/douzero/dmc/models.py")
models_module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(models_module)
model_dict = models_module.model_dict

models = {}
for position in ("landlord", "landlord_up", "landlord_down"):
    model = model_dict[position]()
    state = torch.load(f"{sys.argv[2]}/{position}.ckpt", map_location="cpu", weights_only=True)
    model.load_state_dict(state)
    model.eval()
    models[position] = model

positions = json.load(open(sys.argv[3]))
worst, disagreements = 0.0, 0
for index, p in enumerate(positions):
    infoset = SimpleNamespace(
        player_position=p["position"],
        player_hand_cards=p["hand"],
        other_hand_cards=p["other"],
        last_move=p["last_move"],
        last_move_dict=p["last_move_dict"],
        played_cards=p["played"],
        num_cards_left_dict=p["num_left"],
        bomb_num=p["bomb_num"],
        card_play_action_seq=p["seq"],
        legal_actions=p["actions"],
    )
    obs = get_obs(infoset)
    with torch.no_grad():
        values = models[p["position"]].forward(
            torch.from_numpy(obs["z_batch"]).float(),
            torch.from_numpy(obs["x_batch"]).float(),
            return_value=True,
        )["values"].squeeze(1).tolist()
    error = max(abs(a - b) for a, b in zip(values, p["scores"]))
    worst = max(worst, error)
    if max(range(len(values)), key=values.__getitem__) != 0:
        disagreements += 1
        print(f"position {index}: reference prefers {p['actions'][values.index(max(values))]}, "
              f"port prefers {p['actions'][0]}, gap {max(values) - values[0]:.2e}")

print(f"{len(positions)} positions, worst score difference {worst:.2e}, "
      f"best-move disagreements {disagreements}")
