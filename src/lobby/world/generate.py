import json
import math
import pathlib
import random
import shutil

PACK_FORMAT = 121
SPAWN = (0, 64, 0)
FLAT_REACH, UP_REACH, DOWN_REACH = 3.2, 2.3, 4.2

rng = random.Random(11)
platforms = []
checkpoints = []
commands = []


def add(cx, y, z0, width, length, block):
    half = width // 2
    platform = dict(cx=cx, y=y, z0=z0, z1=z0 + length - 1, x0=cx - half, x1=cx + half, width=width, block=block)
    platforms.append(platform)
    commands.append(f"fill {platform['x0']} {y} {z0} {platform['x1']} {y} {platform['z1']} minecraft:{block}")
    return platform


def reachable(gap, dx, dy, width):
    previous = platforms[-1]
    sideways = max(0, abs(dx) - previous["width"] // 2 - width // 2)
    reach = FLAT_REACH if dy == 0 else UP_REACH if dy > 0 else DOWN_REACH
    return math.hypot(gap, sideways) <= reach


def jump(gap, dx, dy, width, length, block):
    previous = platforms[-1]
    if abs(previous["cx"] + dx) > 10:
        dx = -dx
    assert reachable(gap, dx, dy, width), (gap, dx, dy, width)
    return add(previous["cx"] + dx, previous["y"] + dy, previous["z1"] + gap + 1, width, length, block)


def random_jumps(count, gaps, shifts, rises, width, length, palette):
    for index in range(count):
        while True:
            gap, dx, dy = rng.choice(gaps), rng.choice(shifts), rng.choice(rises)
            if reachable(gap, dx, dy, width):
                break
        jump(gap, dx, dy, width, length, palette[index % len(palette)])


def checkpoint(platform):
    checkpoints.append(platform)


add(SPAWN[0], SPAWN[1], SPAWN[2] - 2, 5, 5, "smooth_quartz")

random_jumps(7, [1, 2, 2], [-1, 0, 1], [0], 1, 1, [
    "red_concrete", "orange_concrete", "yellow_concrete", "lime_concrete",
    "light_blue_concrete", "blue_concrete", "purple_concrete",
])
checkpoint(jump(2, 0, 0, 3, 3, "gold_block"))

random_jumps(8, [1, 2, 2], [-2, -1, 0, 1, 2], [1, 1, 0], 1, 1, ["quartz_block", "chiseled_quartz_block", "quartz_bricks"])
checkpoint(jump(2, 0, 0, 3, 3, "gold_block"))

jump(2, 0, 0, 1, 7, "packed_ice")
random_jumps(4, [3], [-1, 0, 1], [0], 1, 5, ["blue_ice", "packed_ice"])
checkpoint(jump(2, 0, 0, 3, 3, "gold_block"))

approach = jump(2, 0, 0, 3, 4, "stone_bricks")
tower_x, tower_y, tower_z = approach["cx"], approach["y"], approach["z1"] + 1
commands.append(f"fill {tower_x} {tower_y + 1} {tower_z} {tower_x} {tower_y + 4} {tower_z} minecraft:stone_bricks")
checkpoint(add(tower_x, tower_y + 5, tower_z, 3, 3, "gold_block"))
commands.append(f"fill {tower_x} {tower_y + 1} {tower_z - 1} {tower_x} {tower_y + 5} {tower_z - 1} minecraft:ladder[facing=north]")

random_jumps(7, [3, 3, 4], [-1, 0, 1], [-1, -1, -2], 3, 2, ["amethyst_block", "purpur_block"])
checkpoint(jump(2, 0, 0, 3, 3, "gold_block"))

for index, (gap, dx, dy) in enumerate([(3, 0, 0), (2, 1, 1), (3, -1, 0), (2, 0, 1), (3, 1, 0), (2, -1, 1)]):
    jump(gap, dx, dy, 1, 1, ["sea_lantern", "prismarine_bricks"][index % 2])
finish = jump(2, 0, 0, 5, 5, "emerald_block")

floor = min(platform["y"] for platform in platforms) - 10


functions = {
    "load": [
        "team add lobby",
        "team modify lobby collisionRule never",
        "team modify lobby friendlyFire false",
        "gamerule fall_damage false",
        "gamerule pvp false",
        "gamerule advance_time false",
        "gamerule advance_weather false",
        "gamerule spawn_mobs false",
        "gamerule respawn_radius 0",
        "gamerule immediate_respawn true",
        "gamerule show_advancement_messages false",
        "time set noon",
        "weather clear",
    ],
    "build": [
        *commands,
        f"setworldspawn {SPAWN[0]} {SPAWN[1] + 1} {SPAWN[2]}",
    ],
}
out = pathlib.Path(__file__).parent / "datapack"
shutil.rmtree(out, ignore_errors=True)
(out / "data/lobby/function").mkdir(parents=True)
(out / "data/minecraft/tags/function").mkdir(parents=True)
(out / "pack.mcmeta").write_text(json.dumps({"pack": {
    "description": "waity lobby parkour", "min_format": PACK_FORMAT, "max_format": PACK_FORMAT,
}}, indent=2) + "\n")
for name, lines in functions.items():
    (out / f"data/lobby/function/{name}.mcfunction").write_text("\n".join(lines) + "\n")
(out / "data/minecraft/tags/function/load.json").write_text(json.dumps({"values": ["lobby:load"]}) + "\n")

EDGE = 0.3


def zone(platform):
    return {
        "min": [platform["x0"] - EDGE, platform["y"] + 1, platform["z0"] - EDGE],
        "max": [platform["x1"] + 1 + EDGE, platform["y"] + 2.5, platform["z1"] + 1 + EDGE],
        "respawn": [platform["cx"] + 0.5, platform["y"] + 1, (platform["z0"] + platform["z1"]) / 2 + 0.5],
    }


xs = [value for platform in platforms for value in (platform["x0"], platform["x1"])]
(pathlib.Path(__file__).parent / "course.json").write_text(json.dumps({
    "spawn": [SPAWN[0] + 0.5, SPAWN[1] + 1, SPAWN[2] + 0.5],
    "floor": floor,
    "checkpoints": [zone(platform) for platform in checkpoints],
    "finish": zone(finish),
    "chunks": [min(xs) // 16 - 3, max(xs) // 16 + 3, platforms[0]["z0"] // 16 - 3, finish["z1"] // 16 + 3],
    "team": "lobby",
}, indent=2) + "\n")
print(json.dumps({
    "platforms": len(platforms),
    "checkpoints": len(checkpoints),
    "x": [min(xs), max(xs)],
    "y": [min(p["y"] for p in platforms), max(p["y"] for p in platforms)],
    "z": [platforms[0]["z0"], finish["z1"]],
    "floor": floor,
}))
