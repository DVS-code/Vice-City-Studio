// The sea of the world view: a plane that follows the camera, its waves worked out in the shader, mirroring the sky
// (drawn once in a while into a cube map) more as one looks along it. Where the shore is, is not known: no foam.
import * as THREE from 'three';

/** Side of the plane, metres: past the horizon of the fog. */
const SIDE = 60000;

const vertexShader = /* glsl */ `
varying vec3 vWorld;
#include <fog_pars_vertex>
void main() {
  vec4 world = modelMatrix * vec4(position, 1.0);
  vWorld = world.xyz;
  vec4 mvPosition = viewMatrix * world;
  gl_Position = projectionMatrix * mvPosition;
  #include <fog_vertex>
}
`;

const fragmentShader = /* glsl */ `
uniform float time;
uniform vec3 sunDirection;
uniform vec3 sunColor;
uniform vec3 body;
uniform vec3 shallow;
uniform samplerCube sky;
varying vec3 vWorld;
#include <fog_pars_fragment>

// Slope of one wave train; far from it, a wave smaller than a pixel is left out.
vec2 slope(vec2 at, vec2 dir, float len, float height, float speed, float away) {
  float k = 6.2831853 / len;
  float reach = away / (len * 16.0);
  float fade = 1.0 / (1.0 + reach * reach);
  return normalize(dir) * k * height * fade * cos(dot(normalize(dir), at) * k + time * speed);
}

void main() {
  vec3 toEye = cameraPosition - vWorld;
  float away = length(toEye);
  vec3 view = toEye / away;
  // Bent, or the trains would line up into stripes.
  vec2 at = vWorld.xz + 3.0 * vec2(sin(vWorld.z * 0.043 + time * 0.1), sin(vWorld.x * 0.057 - time * 0.07))
    + 1.2 * vec2(sin(vWorld.z * 0.21), sin(vWorld.x * 0.17));
  vec2 g = slope(at, vec2(1.0, 0.3), 34.0, 0.22, 0.9, away)
    + slope(at, vec2(0.6, -1.0), 19.0, 0.13, 1.2, away)
    + slope(at, vec2(-0.4, 1.0), 11.0, 0.07, 1.6, away)
    + slope(at, vec2(-1.0, -0.2), 6.0, 0.035, 2.1, away)
    + slope(at, vec2(0.2, 1.0), 3.1, 0.016, 2.9, away)
    + slope(at, vec2(1.0, 1.0), 1.7, 0.008, 3.8, away);
  vec3 normal = normalize(vec3(-g.x, 1.0, -g.y));
  float facing = max(dot(normal, view), 0.0);
  float fresnel = 0.02 + 0.98 * pow(1.0 - facing, 5.0);
  vec3 mirrored = reflect(-view, normal);
  mirrored.y = abs(mirrored.y);
  vec3 reflected = textureCube(sky, mirrored).rgb;
  vec3 depth = mix(body, shallow, facing * 0.5);
  float glint = pow(max(dot(normal, normalize(view + sunDirection)), 0.0), 420.0) * step(0.0, sunDirection.y);
  vec3 color = mix(depth, reflected, fresnel) + sunColor * glint * 6.0;
  gl_FragColor = vec4(color, mix(0.9, 1.0, fresnel));
  #include <tonemapping_fragment>
  #include <colorspace_fragment>
  #include <fog_fragment>
}
`;

export class Sea {
  readonly mesh: THREE.Mesh;
  private readonly target = new THREE.WebGLCubeRenderTarget(128, { type: THREE.HalfFloatType });
  private readonly mirror = new THREE.CubeCamera(1, 80000, this.target);
  private readonly material: THREE.ShaderMaterial;

  constructor() {
    this.material = new THREE.ShaderMaterial({
      vertexShader,
      fragmentShader,
      fog: true,
      transparent: true,
      uniforms: THREE.UniformsUtils.merge([
        THREE.UniformsLib.fog,
        {
          time: { value: 0 },
          sunDirection: { value: new THREE.Vector3(0, 1, 0) },
          sunColor: { value: new THREE.Color(1, 1, 1) },
          body: { value: new THREE.Color(0x0b2a3d) },
          shallow: { value: new THREE.Color(0x1d6470) },
          sky: { value: null },
        },
      ]),
    });
    // The cube map after the merge, which would copy it.
    this.uniform('sky', this.target.texture);
    const geometry = new THREE.PlaneGeometry(SIDE, SIDE);
    geometry.rotateX(-Math.PI / 2);
    this.mesh = new THREE.Mesh(geometry, this.material);
    // Just under sea level: low ground near the shore stays dry.
    this.mesh.position.y = -0.6;
    this.mesh.frustumCulled = false;
    this.mesh.renderOrder = 1;
    // Only what is on layer 1 is mirrored: the sky.
    for (const eye of this.mirror.children) eye.layers.set(1);
  }

  private uniform(name: string, value: unknown) {
    const uniform = this.material.uniforms[name];
    if (uniform) uniform.value = value;
  }

  /** The light of the hour: where the sun is, its colour, and how bright the water's own colour is (0 to 1). */
  light(sunDirection: THREE.Vector3, sunColor: THREE.Color, day: number) {
    this.uniform('sunDirection', sunDirection.clone());
    this.uniform('sunColor', sunColor.clone().multiplyScalar(day));
    const dim = 0.12 + 0.88 * day;
    this.uniform('body', new THREE.Color(0x0b2a3d).multiplyScalar(dim));
    this.uniform('shallow', new THREE.Color(0x1d6470).multiplyScalar(dim));
  }

  /** Keeps under the camera, and moves the waves. */
  follow(camera: THREE.Camera, seconds: number) {
    this.mesh.position.x = camera.position.x;
    this.mesh.position.z = camera.position.z;
    this.uniform('time', seconds);
  }

  /** Draws the sky into the cube map the water mirrors. Shadows are not drawn again for it. */
  mirrorSky(renderer: THREE.WebGLRenderer, scene: THREE.Scene, eye: THREE.Vector3) {
    const shadows = renderer.shadowMap.autoUpdate;
    renderer.shadowMap.autoUpdate = false;
    this.mirror.position.copy(eye);
    this.mirror.update(renderer, scene);
    renderer.shadowMap.autoUpdate = shadows;
  }

  dispose() {
    this.mesh.geometry.dispose();
    this.material.dispose();
    this.target.dispose();
  }
}
