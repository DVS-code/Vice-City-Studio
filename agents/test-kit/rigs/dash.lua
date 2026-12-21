-- the player sits in CAR, the pad drives, the camera looks at the gauges: EYE and AT are (forward, right, up) in the car
local ON = 0xD33613CFE552CF8A
try("time", game.time, HOUR or 13, 0)
local c = place(CAR, 3, -16, TURN)
try("enter", player.enter, c.car)
wait(1500)
try("engine", vehicle.engine, c.car, true)
if LIGHTS then try("lights", vehicle.lights, c.car, true, false) end
local stop, said = os.clock() + (SECONDS or 60), 0
local E, A = EYE, AT
T0 = os.clock()
if gauges_always then try('gauges', gauges_always, 1); try('gauges', gauges_always) end
pcall(camera.off)
log(at(), "DASH", CAR)
while os.clock() < stop do
  local x, y, z = entity.position(c.car)
  local h = math.rad(entity.heading(c.car))
  local ux, uy = -math.sin(h), math.cos(h)
  local function p(f, s, u) return x + ux * f + uy * s, y + uy * f - ux * s, z + u end
  local a1, a2, a3 = p(E[1], E[2], E[3])
  local b1, b2, b3 = p(A[1], A[2], A[3])
  if not OWNCAM or (CAMFROM and os.clock()-T0 > CAMFROM) then pcall(camera.look, a1, a2, a3, b1, b2, b3, FOV or 45) end
  if os.clock() > said then
    said = os.clock() + 1
    local ok, on = pcall(native, ON, c.car)
    if KEEPON and ok and on % 256 == 0 then try("engine", vehicle.engine, c.car, true) end
    log(at(), "state", "engine " .. tostring(ok and on % 256), string.format("speed %.1f", vehicle.speed(c.car)))
  end
  wait(0)
end
log("RIG DONE")
wait(1500)
