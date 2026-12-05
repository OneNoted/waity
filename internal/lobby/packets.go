package lobby

import (
	"encoding/binary"
	"math"

	"github.com/gigantino/waity/internal/mc"
)

const (
	loginHello        = 1
	loginFinished     = 2
	loginKey          = 1
	loginAcknowledged = 3

	configFinish    = 3
	configKeepAlive = 4
	configPing      = 5

	outAddEntity        = 1
	outCommands         = 16
	outDisconnect       = 32
	outPositionSync     = 35
	outKeepAlive        = 45
	outChunk            = 46
	outLogin            = 50
	outMoveEntityPos    = 54
	outPing             = 62
	outPlayerInfoRemove = 70
	outPlayerInfoUpdate = 71
	outPlayerPosition   = 73
	outRemoveEntities   = 78
	outRotateHead       = 85
	outServerData       = 88
	outActionBar        = 89
	outSetEntityData    = 101
	outSetPlayerTeam    = 111
	outSetTime          = 115
	outSound            = 119
	outSystemChat       = 124
	outTransfer         = 132
	outWaypoint         = 141

	inAcceptTeleport = 0
	inChatCommand    = 7
	inChat           = 9
	inMovePos        = 30
	inMovePosRot     = 31
	inMoveRot        = 32

	playerEntityType = 159
	skinPartsIndex   = 16
	allSkinParts     = 0x7f
	keepLook         = 1<<3 | 1<<4
	sourceRecords    = 2
)

func doubles(out []byte, values ...float64) []byte {
	for _, v := range values {
		out = binary.BigEndian.AppendUint64(out, math.Float64bits(v))
	}
	return out
}

func floats(out []byte, values ...float32) []byte {
	for _, v := range values {
		out = binary.BigEndian.AppendUint32(out, math.Float32bits(v))
	}
	return out
}

func angle(degrees float32) byte {
	return byte(int32(math.Floor(float64(degrees) * 256 / 360)))
}

func boolean(v bool) byte {
	if v {
		return 1
	}
	return 0
}

func properties(out []byte, props []Property) []byte {
	out = mc.AppendVarInt(out, int32(len(props)))
	for _, prop := range props {
		out = mc.AppendString(out, prop.Name)
		out = mc.AppendString(out, prop.Value)
		out = append(out, boolean(prop.Signature != ""))
		if prop.Signature != "" {
			out = mc.AppendString(out, prop.Signature)
		}
	}
	return out
}

func loginFinishedPacket(profile Profile, session [16]byte) []byte {
	out := append([]byte{}, profile.ID[:]...)
	out = mc.AppendString(out, profile.Name)
	out = properties(out, profile.Properties)
	return mc.Frame(loginFinished, append(out, session[:]...))
}

func playerInfoPacket(profile Profile, ping int32) []byte {
	out := []byte{0xff, 1}
	out = append(out, profile.ID[:]...)
	out = mc.AppendString(out, profile.Name)
	out = properties(out, profile.Properties)
	out = mc.AppendVarInt(append(out, 0, 2, 1), ping)
	out = append(out, 0, 0, 1)
	return mc.Frame(outPlayerInfoUpdate, out)
}

func playerInfoRemovePacket(id [16]byte) []byte {
	return mc.Frame(outPlayerInfoRemove, append([]byte{1}, id[:]...))
}

func addPlayerPacket(entity int32, id [16]byte, at position) []byte {
	out := mc.AppendVarInt(nil, entity)
	out = append(out, id[:]...)
	out = mc.AppendVarInt(out, playerEntityType)
	out = doubles(out, at.x, at.y, at.z)
	out = append(out, 0, angle(at.pitch), angle(at.yaw), angle(at.yaw), 0)
	return mc.Frame(outAddEntity, out)
}

func skinPartsPacket(entity int32) []byte {
	return mc.Frame(outSetEntityData, append(mc.AppendVarInt(nil, entity), skinPartsIndex, 0, allSkinParts, 0xff))
}

func positionSyncPacket(entity int32, at position) []byte {
	out := append(mc.AppendVarInt(nil, entity), 0)
	out = doubles(out, at.x, at.y, at.z)
	out = floats(out, at.yaw, at.pitch)
	return mc.Frame(outPositionSync, append(out, boolean(at.onGround)))
}

func rotateHeadPacket(entity int32, yaw float32) []byte {
	return mc.Frame(outRotateHead, append(mc.AppendVarInt(nil, entity), angle(yaw)))
}

func removeEntityPacket(entity int32) []byte {
	return mc.Frame(outRemoveEntities, mc.AppendVarInt([]byte{1}, entity))
}

func teleportPacket(sequence int32, at position, relative int32) []byte {
	out := mc.AppendVarInt(nil, sequence)
	out = doubles(out, at.x, at.y, at.z, 0, 0, 0)
	out = floats(out, at.yaw, at.pitch)
	return mc.Frame(outPlayerPosition, binary.BigEndian.AppendUint32(out, uint32(relative)))
}

func chatPacket(message component) []byte {
	return mc.Frame(outSystemChat, append(message.nbt(), 0))
}

func actionBarPacket(message component) []byte {
	return mc.Frame(outActionBar, message.nbt())
}

func transferPacket(host string, port int32) []byte {
	return mc.Frame(outTransfer, mc.AppendVarInt(mc.AppendString(nil, host), port))
}

func keepAlivePacket(id int64) []byte {
	return mc.Frame(outKeepAlive, binary.BigEndian.AppendUint64(nil, uint64(id)))
}

func teamJoinPacket(team string, names ...string) []byte {
	out := append(mc.AppendString(nil, team), 3)
	out = mc.AppendVarInt(out, int32(len(names)))
	for _, name := range names {
		out = mc.AppendString(out, name)
	}
	return mc.Frame(outSetPlayerTeam, out)
}

func soundPacket(h hit, at position) []byte {
	body := append(mc.AppendString([]byte{0}, h.sound), 0)
	body = mc.AppendVarInt(body, sourceRecords)
	for _, v := range []float64{at.x, at.y + eyeHeight, at.z} {
		body = binary.BigEndian.AppendUint32(body, uint32(int32(v*8)))
	}
	body = floats(body, h.volume, h.pitch)
	return mc.Frame(outSound, binary.BigEndian.AppendUint64(body, 0))
}

func commandsPacket(names ...string) []byte {
	out := mc.AppendVarInt(nil, int32(len(names)+1))
	out = mc.AppendVarInt(append(out, 0), int32(len(names)))
	for index := range names {
		out = mc.AppendVarInt(out, int32(index+1))
	}
	for _, name := range names {
		out = mc.AppendString(append(out, 0x05, 0), name)
	}
	return mc.Frame(outCommands, append(out, 0))
}
