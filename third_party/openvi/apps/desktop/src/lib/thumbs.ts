// Small pictures of models, drawn once each by one hidden view: import this module with `import()`.
import * as THREE from 'three';

import { modelPreview } from './model';
import { loadGlb } from './scene';

const SIZE = 144;

/** Pictures kept: a long scroll through a list drops the oldest. */
const KEPT = 600;

const pictures = new Map<string, Promise<string>>();
const waiting: (() => Promise<void>)[] = [];
let working = false;

/** Asked for last, drawn first: what is on screen now matters more than what was scrolled past. */
async function work() {
  if (working) return;
  working = true;
  try {
    for (let next = waiting.pop(); next; next = waiting.pop()) await next();
  } finally {
    working = false;
  }
}

let renderer: THREE.WebGLRenderer | null = null;

function draw(object: THREE.Object3D): string {
  renderer ??= new THREE.WebGLRenderer({ antialias: true, alpha: true, preserveDrawingBuffer: true });
  renderer.setSize(SIZE, SIZE, false);
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  const scene = new THREE.Scene();
  scene.add(new THREE.HemisphereLight(0xffffff, 0x3a3a3a, 2));
  const sun = new THREE.DirectionalLight(0xffffff, 2);
  sun.position.set(3, 5, 6);
  scene.add(sun, object);
  const box = new THREE.Box3().setFromObject(object);
  const centre = box.getCenter(new THREE.Vector3());
  const radius = Math.max(box.getSize(new THREE.Vector3()).length() / 2, 0.01);
  const camera = new THREE.PerspectiveCamera(30, 1, radius / 50, radius * 50);
  // People face +Z: pictures are taken from a little to their side.
  camera.position.copy(centre).add(new THREE.Vector3(0.5, 0.25, 1).normalize().multiplyScalar(radius * 3.9));
  camera.lookAt(centre);
  renderer.render(scene, camera);
  return renderer.domElement.toDataURL('image/webp', 0.85);
}

function release(object: THREE.Object3D) {
  object.traverse((child) => {
    if (!(child instanceof THREE.Mesh)) return;
    const geometry: unknown = child.geometry;
    if (geometry instanceof THREE.BufferGeometry) geometry.dispose();
    const own: unknown = child.material;
    for (const material of Array.isArray(own) ? own : [own]) {
      if (!(material instanceof THREE.Material)) continue;
      for (const value of Object.values(material)) if (value instanceof THREE.Texture) value.dispose();
      material.dispose();
    }
  });
}

/** A picture of the model at `path` (`<archive>#<offset>`), as a data URL; its model is exported the first time. */
export function thumbnail(root: string, path: string): Promise<string> {
  let pending = pictures.get(path);
  if (pending) return pending;
  pending = new Promise((resolve, reject) => {
    waiting.push(async () => {
      try {
        const loaded = await loadGlb(await modelPreview(root, path), []);
        resolve(draw(loaded.scene));
        release(loaded.scene);
      } catch (error) {
        reject(error instanceof Error ? error : new Error(String(error)));
      }
    });
    void work();
  });
  pictures.set(path, pending);
  const oldest = pictures.keys().next().value;
  if (pictures.size > KEPT && oldest !== undefined) pictures.delete(oldest);
  return pending;
}
