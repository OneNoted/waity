package lobby

import "fmt"

type Course struct {
	Spawn       [3]float64 `json:"spawn"`
	Floor       float64    `json:"floor"`
	Checkpoints []Zone     `json:"checkpoints"`
	Finish      Zone       `json:"finish"`
	Chunks      [4]int32   `json:"chunks"`
	Team        string     `json:"team"`
}

type Zone struct {
	Min     [3]float64 `json:"min"`
	Max     [3]float64 `json:"max"`
	Respawn [3]float64 `json:"respawn"`
}

func (z Zone) holds(at position) bool {
	return at.x >= z.Min[0] && at.x < z.Max[0] &&
		at.y >= z.Min[1] && at.y < z.Max[1] &&
		at.z >= z.Min[2] && at.z < z.Max[2]
}

func (c Course) keepsChunk(x, z int32) bool {
	return x >= c.Chunks[0] && x <= c.Chunks[1] && z >= c.Chunks[2] && z <= c.Chunks[3]
}

func (l *Lobby) referee(p *player) {
	if p.at.y < l.course.Floor {
		target := l.course.Spawn
		if p.checkpoint > 0 {
			target = l.course.Checkpoints[p.checkpoint-1].Respawn
		}
		l.move(p, target)
		return
	}
	for index := p.checkpoint; index < len(l.course.Checkpoints); index++ {
		if l.course.Checkpoints[index].holds(p.at) {
			p.checkpoint = index + 1
			l.send(p, actionBarPacket(component{Text: fmt.Sprintf("Checkpoint %d of %d", p.checkpoint, len(l.course.Checkpoints)), Color: "gold"}))
			return
		}
	}
	if l.course.Finish.holds(p.at) {
		p.checkpoint = 0
		l.everyone(chatPacket(component{Text: p.profile.Name + " finished the parkour.", Color: "green"}))
		l.move(p, l.course.Spawn)
	}
}

func (l *Lobby) move(p *player, to [3]float64) {
	p.teleport++
	p.pending = p.teleport
	p.at.x, p.at.y, p.at.z, p.at.onGround = to[0], to[1], to[2], true
	l.send(p, teleportPacket(p.teleport, position{x: to[0], y: to[1], z: to[2]}, keepLook))
	l.others(p, positionSyncPacket(p.entity, p.at))
}
