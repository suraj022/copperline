// Turns STEP files into triangles away from the window, so turning the board
// stays smooth meanwhile. The reading is done by occt-import-js (OpenCascade),
// kept with its licences in vendor/occt.

importScripts('vendor/occt/occt-import-js.js');

const reader = occtimportjs({ locateFile: path => `vendor/occt/${path}` });
const PLAIN = [0.55, 0.57, 0.6];
const DETAIL = { linearUnit: 'millimeter', linearDeflectionType: 'absolute_value', linearDeflection: 0.02, angularDeflection: 0.4 };

// OpenCascade hands colours over as amounts of light. The file, the screen and
// other programs use the brighter sRGB numbers, so they are turned back.
const forScreen = c => c.map(v => (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055));

const read = async text => (await reader).ReadStepFile(new TextEncoder().encode(text), DETAIL);

// What a mesh looks like wherever it has been put: how its triangles are shared
// among its faces, and its surface.
function likeness(mesh) {
  const p = mesh.attributes.position.array, index = mesh.index.array;
  let surface = 0;
  for (let t = 0; t < index.length; t += 3) {
    const [a, b, c] = [3 * index[t], 3 * index[t + 1], 3 * index[t + 2]];
    const u = [p[b] - p[a], p[b + 1] - p[a + 1], p[b + 2] - p[a + 2]], v = [p[c] - p[a], p[c + 1] - p[a + 1], p[c + 2] - p[a + 2]];
    surface += Math.hypot(u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]) / 2;
  }
  return `${(mesh.brep_faces || []).map(f => f.last).join(',')} ${surface.toPrecision(3)}`;
}

// The reader loses the colours of single faces in a model made of several parts.
// With the links between the parts taken out it reads each part by itself,
// colours and all, though no longer in its place. So the places come from the
// first reading and the colours from a second.
async function faceColours(text, meshes) {
  const lost = meshes.some(m => (m.brep_faces || []).some(f => !f.color));
  if (!lost || !text.includes('NEXT_ASSEMBLY_USAGE_OCCURRENCE')) return new Map();
  const apart = await read(text.replace(/#\d+\s*=\s*(CONTEXT_DEPENDENT_SHAPE_REPRESENTATION|NEXT_ASSEMBLY_USAGE_OCCURRENCE)\s*\([^;]*;/g, ''));
  return new Map((apart.success ? apart.meshes : []).map(m => [likeness(m), m.brep_faces || []]));
}

onmessage = async ({ data: { key, text } }) => {
  try {
    const result = await read(text);
    if (!result.success) throw new Error('the file could not be read');
    const found = await faceColours(text, result.meshes).catch(() => new Map());
    const triangles = result.meshes.reduce((n, m) => n + m.index.array.length / 3, 0);
    const positions = new Float32Array(triangles * 9), normals = new Float32Array(triangles * 9), colours = new Float32Array(triangles * 9);
    const low = [Infinity, Infinity, Infinity], high = [-Infinity, -Infinity, -Infinity];
    let at = 0;
    for (const mesh of result.meshes) {
      const p = mesh.attributes.position.array, n = mesh.attributes.normal?.array, index = mesh.index.array;
      // Faces may be coloured one by one, else the whole solid.
      const faces = mesh.brep_faces || [];
      const again = found.size ? found.get(likeness(mesh)) : null;
      const shades = faces.map((f, i) => f.color || again?.[i]?.color || mesh.color).map(c => (c ? forScreen(c) : PLAIN));
      const whole = mesh.color ? forScreen(mesh.color) : PLAIN;
      let face = 0;
      for (let t = 0; t * 3 < index.length; t++) {
        while (face < faces.length - 1 && t > faces[face].last) face++;
        const colour = shades[face] || whole;
        for (let corner = 0; corner < 3; corner++, at += 3) {
          const v = 3 * index[3 * t + corner];
          for (let axis = 0; axis < 3; axis++) {
            const value = p[v + axis];
            positions[at + axis] = value;
            normals[at + axis] = n ? n[v + axis] : 0;
            colours[at + axis] = colour[axis];
            if (value < low[axis]) low[axis] = value;
            if (value > high[axis]) high[axis] = value;
          }
        }
      }
    }
    postMessage({ key, positions, normals, colours, low, high }, [positions.buffer, normals.buffer, colours.buffer]);
  } catch (e) {
    postMessage({ key, error: String(e) });
  }
};
