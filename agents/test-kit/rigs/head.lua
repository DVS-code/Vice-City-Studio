log("rig waits for the game")
game.ready()
t0 = os.clock()
log("EPOCH " .. os.time())
function at() return string.format("%6.1f", os.clock() - t0) end
function try(what, f, ...)
  local r = table.pack(pcall(f, ...))
  log(at(), what, table.unpack(r, 1, r.n))
  return table.unpack(r, 2, r.n)
end
try("noon", game.time, HOUR or 14, 0)
try("freeze", game.freeze_time, true)
try("invincible", player.invincible, true)
try("weather", game.weather, "SUNNY")
try("traffic", game.traffic, 0)
wait(3000)
-- the game starts with him in a car: out of its way
-- always the same spot, the same light
for i = 1, 15 do
  pcall(player.teleport, -2754.576, 827.227, 3.6)
  wait(1500)
  local x, y, z = player.position()
  if math.abs(x + 2754.576) + math.abs(y - 827.227) < 6 then log(at(), "there", i) break end
end
X, Y, Z = player.position()
H = 0
local r = math.rad(H)
FX, FY = -math.sin(r), math.cos(r)
log(at(), "player at", X, Y, Z, "heading", H, "in", player.vehicle())
function place(name, ahead, side, turn)
  local car
  for i = 1, 20 do
    local r = RECIPES and RECIPES[name]
    if r then car = try("recipe " .. name, vehicle.spawn_recipe, name, r, X + FX * ahead + FY * side, Y + FY * ahead - FX * side, Z + 0.5, H + (turn or 90))
    else car = try("spawn " .. name, vehicle.spawn, name) end
    if car then break end
    wait(1500)
  end
  wait(1000)
  local px, py = X + FX * ahead + FY * side, Y + FY * ahead - FX * side
  try("move", entity.move, car, px, py, Z + 0.3)
  try("turn", entity.turn, car, H + (turn or 90))
  wait(2000)
  local cx, cy, cz = entity.position(car)
  return { car = car, x = cx, y = cy, z = cz, h = math.rad(H + (turn or 90)) }
end
-- angle a round the car (0 its front, 90 its left), distance d, height e, looking at height l; off: metres towards its front; side: to its left
function view(c, name, a, d, e, l, fov, ms, off, side)
  local b = c.h + math.rad(a)
  local vx, vy = -math.sin(b), math.cos(b)
  local fx, fy = -math.sin(c.h), math.cos(c.h)
  local ox, oy = fx * (off or 0) - fy * (side or 0), fy * (off or 0) + fx * (side or 0)
  pcall(camera.look, c.x + ox + vx * d, c.y + oy + vy * d, c.z + e, c.x + ox, c.y + oy, c.z + (l or 0.4), fov or 45)
  log(at(), "view", name)
  wait(ms or 2500)
end
