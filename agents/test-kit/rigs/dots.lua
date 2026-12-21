-- each car in turn at night with its lights on: the rear from both sides, close
try("night", game.time, 23, 0)
for i, n in ipairs(CARS) do
  local c = place(n, 3, -16, 270)
  try("enter", player.enter, c.car)
  local t = os.clock() + 9
  local on = 0
  while os.clock() < t and on < 12 do
    pcall(vehicle.engine, c.car, true)
    pcall(vehicle.lights, c.car, true, false)
    local ok, e = pcall(native, 0xD33613CFE552CF8A, c.car)
    if ok and e % 256 ~= 0 then on = on + 1 end
    wait(250)
  end
  log(at(), "engine on for", on, "in", player.vehicle())
  c.x, c.y, c.z = entity.position(c.car)
  c.h = math.rad(entity.heading(c.car))
  view(c, n .. " rear", 168, 4.2, 0.9, 0.45, 38, 3500)
  view(c, n .. " rear2", 200, 4.2, 0.9, 0.45, 38, 2500)
  if FAR then view(c, n .. " far", 172, 70, 4, 0.8, 8, 3000) end
  if FRONT then view(c, n .. " front", 15, 4.2, 0.9, 0.35, 38, 2500) end
  if i < #CARS then try("away", entity.move, c.car, X + FX * 70, Y + FY * 70 + 8 * i, Z + 1) wait(1500) end
end
log("RIG DONE")
wait(3000)
