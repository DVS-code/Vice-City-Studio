-- the player's face and body up close, from in front, the quarter and the side
local ok, hd = pcall(player.heading)
local r = math.rad(ok and hd or 0)
log(at(), "heading", hd)
function shot(name, ang, d, up, look_up, fov)
  local b = r + math.rad(ang)
  local vx, vy = -math.sin(b), math.cos(b)
  pcall(camera.look, X + vx * d, Y + vy * d, Z + up, X, Y, Z + look_up, fov)
  log(at(), "view", name)
  wait(3000)
end
for _, zz in ipairs({0.45, 0.6, 0.75}) do shot("front " .. zz, 0, 0.9, zz, zz, 30) end
shot("quarter", 40, 0.9, 0.6, 0.6, 30)
shot("side", 90, 0.9, 0.6, 0.6, 30)
shot("neck", 15, 0.7, 0.45, 0.4, 30)
shot("body", 0, 2.8, 0.3, 0.0, 45)
log("RIG DONE")
wait(1500)
