-- forward and reverse pulls from rest, each from the same spot: after every pedal is let go the car is repaired, put back
-- where it started, facing the same way, and stopped; CARS one after another, PER seconds each; logged as accel.lua does
local PRESSED = 0x6A8DA5B50C5DE432
local INP = { brake = 0x6E1F639B, gas = 0x5B9FD4E2 }
local function drive(name, seconds)
  local c = place(name, 3, -16, TURN)
  local deg = math.deg(c.h)
  try("enter", player.enter, c.car)
  wait(1500)
  try("engine", vehicle.engine, c.car, true)
  log(at(), "DRIVE", name)
  local was, stop, said, reset = {}, os.clock() + seconds, 0, nil
  while os.clock() < stop do
    for n, h in pairs(INP) do
      local ok, r = pcall(native, PRESSED, 0, h)
      local on = ok and (r % 256) ~= 0
      if on ~= (was[n] or false) then
        was[n] = on; log(at(), "input", n, on and "down" or "up")
        if not on then reset = os.clock() + 0.4 end
      end
    end
    if reset and os.clock() > reset then
      reset = nil
      pcall(vehicle.repair, c.car)
      pcall(entity.move, c.car, c.x, c.y, c.z + 0.3)
      pcall(entity.turn, c.car, deg)
      pcall(vehicle.boost, 0, c.car)
      log(at(), "reset")
    end
    if os.clock() > said then
      said = os.clock() + 0.1
      local x, y, z = entity.position(c.car)
      local hd = entity.heading(c.car)
      log(at(), string.format("S %.2f %.2f %.2f %.1f %.2f", x, y, z, hd, vehicle.speed(c.car)))
      local b = math.rad(hd + 150)
      pcall(camera.look, x - math.sin(b) * 6, y + math.cos(b) * 6, z + 1.6, x, y, z + 0.5, 50)
    end
    wait(0)
  end
  pcall(player.teleport, X, Y, Z)
  wait(1500)
  pcall(entity.delete, c.car)
  wait(1000)
end
for i, name in ipairs(CARS) do drive(name, PER or 130) end
log("RIG DONE")
wait(1500)
