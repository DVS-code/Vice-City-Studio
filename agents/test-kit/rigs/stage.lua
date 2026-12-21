-- the Map Editor's own-model test: a model placed at SX, SY, SZ (default the downtown spot of 2026-12-21), seen from
-- around (SD metres away), from under it and from close by; the sun at HOUR (head.lua) for its shadow
SX, SY, SZ, SD, GZ = SX or -1026, SY or -835, SZ or 20.4, SD or 75, GZ or 3.5
-- the player stays where head.lua put them when that is near enough (NEAR metres): a teleport from there was undone by
-- the game within 5 s (runs st5, st6: the player ended at -1117.6, 6772.9), downtown too
-- the save's own spot (-1117.6, 6772.9) took the player back about 10 s after head.lua's teleport (runs st5 to st8), and the
-- world streams around the player, not the camera: the player (or their car) is held near the model until it stays there
for i = 1, (SETTLE or 30) do
  local x, y = player.position()
  if math.abs(x - SX) + math.abs(y - SY + SD - 10) > 20 then
    local car = select(2, pcall(player.vehicle))
    if car then try("car there", entity.move, car, SX + 8, SY - SD + 10, GZ) else try("there", player.teleport, SX + 8, SY - SD + 10, GZ) end
  end
  wait(1000)
end
log(at(), "player", player.position())
local near = select(1, pcall(object.near, SX, SY, SZ, SD)) and object.near(SX, SY, SZ, SD) or ""
for line in near:gmatch("[^\n]+") do if line:find("object") or line:find("building") then log("near", line) end end
local function look(name, a, d, e, l, fov)
  local r = math.rad(a)
  pcall(camera.look, SX - math.sin(r) * d, SY - math.cos(r) * d, SZ + e, SX, SY, SZ + (l or 0), fov or 50)
  log(at(), "view", name)
  wait(4000)
end
look("south", 0, SD, 12, 0)
look("south-east", -45, SD, 20, 0)
look("east", -90, SD, 12, 0)
look("north", 180, SD, 12, 0)
look("west", 90, SD, 12, 0)
look("south close", 0, 35, 2, 2, 60)
look("under", 10, 18, -12, 0, 70)
look("above", 0, 50, 45, -10, 55)
-- its collision: the player's car let fall from DROP metres over the model's place lands on what it has there
if DROP then
  local car = select(2, pcall(player.vehicle))
  if car then try("drop", entity.move, car, SX, SY, SZ + DROP) else try("drop", player.teleport, SX, SY, SZ + DROP) end
  pcall(camera.look, SX - 25, SY - 25, SZ + DROP, SX, SY, SZ + DROP - 15, 60)
  for i = 1, 6 do wait(1000) log(at(), "fallen to", player.position()) end
end
log("RIG DONE")
wait(3000)
