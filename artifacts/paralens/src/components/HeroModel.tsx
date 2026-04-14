import { useEffect, useRef, useState, type ReactNode } from "react";

function smoothstep(e0: number, e1: number, x: number): number {
  const t = Math.max(0, Math.min(1, (x - e0) / (e1 - e0)));
  return t * t * (3 - 2 * t);
}

export default function HeroModel({ children }: { children?: ReactNode }) {
  const canvasHostRef = useRef<HTMLDivElement>(null);
  const [isLoaded, setIsLoaded] = useState(false);
  const loadedReportedRef = useRef(false);

  useEffect(() => {
    const host = canvasHostRef.current;
    if (!host) return;

    let teardown: (() => void) | undefined;
    let cancelled = false;

    const start = async () => {
      const THREE = await import("three");
      if (cancelled || !host.isConnected) return;

      await new Promise<void>((resolve) => {
        const id = window.setInterval(() => {
          if (host.clientWidth > 0 && host.clientHeight > 0) {
            window.clearInterval(id);
            resolve();
          }
        }, 10);
        window.setTimeout(() => {
          window.clearInterval(id);
          resolve();
        }, 1500);
      });

      if (cancelled || !host.clientWidth || !host.isConnected) return;

      const BG = 0x050508;
      const DOT = 0xc8cdd8;
      const GLOW = 0x4de3ff;
      const SPARK = 0xa78bfa;

      const clock = new THREE.Clock();
      let animationId = 0;

      const scene = new THREE.Scene();
      scene.background = new THREE.Color(BG);
      scene.fog = new THREE.FogExp2(BG, 0.018);

      const cameraBaseY = 8;
      const cameraBaseZ = 25;

      const aspect = host.clientWidth / host.clientHeight;
      const camera = new THREE.PerspectiveCamera(58, aspect, 0.1, 300);
      camera.position.set(0, cameraBaseY, cameraBaseZ);
      camera.lookAt(0, 0, 0);

      let renderer: THREE.WebGLRenderer;
      try {
        renderer = new THREE.WebGLRenderer({
          antialias: false,
          powerPreference: "high-performance",
        });
      } catch {
        setIsLoaded(true);
        return;
      }
      if (!renderer.getContext()) {
        renderer.dispose();
        setIsLoaded(true);
        return;
      }
      renderer.setSize(host.clientWidth, host.clientHeight);
      renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
      host.appendChild(renderer.domElement);

      const GRID_W = 90;
      const GRID_D = 55;
      const STEP = 0.52;

      const cols = Math.floor(GRID_W / STEP);
      const rows = Math.floor(GRID_D / STEP);
      const N = cols * rows;

      const positions = new Float32Array(N * 3);
      const basePos = new Float32Array(N * 3);
      const opacities = new Float32Array(N);
      const seeds = new Float32Array(N);

      let idx = 0;
      for (let r = 0; r < rows; r++) {
        for (let c = 0; c < cols; c++) {
          const x = (c - cols / 2) * STEP;
          const z = (r - rows / 2) * STEP;

          basePos[idx * 3] = x;
          basePos[idx * 3 + 1] = 0;
          basePos[idx * 3 + 2] = z;
          positions[idx * 3] = x;
          positions[idx * 3 + 1] = 0;
          positions[idx * 3 + 2] = z;

          const dz = Math.abs(z) / (GRID_D / 2);
          const dx = Math.abs(x) / (GRID_W / 2);
          const rad = Math.sqrt(dx * dx + dz * dz);
          opacities[idx] = Math.max(0, 1 - Math.pow(rad, 1.6) * 0.9);
          seeds[idx] = Math.random();
          idx++;
        }
      }

      const waveGeometry = new THREE.BufferGeometry();
      waveGeometry.setAttribute("position", new THREE.BufferAttribute(positions, 3));
      waveGeometry.setAttribute("basePosition", new THREE.BufferAttribute(basePos, 3));
      waveGeometry.setAttribute("opacity", new THREE.BufferAttribute(opacities, 1));
      waveGeometry.setAttribute("seed", new THREE.BufferAttribute(seeds, 1));

      const waveMaterial = new THREE.ShaderMaterial({
        uniforms: {
          uTime: { value: 0 },
          uDot: { value: new THREE.Color(DOT) },
          uSize: { value: 3.2 * Math.min(window.devicePixelRatio, 2) },
          uFadeIn: { value: 0.0 },
        },
        vertexShader: `
      attribute float opacity;
      attribute vec3  basePosition;
      attribute float seed;
      uniform float uTime;
      uniform float uSize;
      uniform float uFadeIn;
      varying float vOpacity;
      void main() {
        vOpacity = opacity * uFadeIn;
        vec3 pos = basePosition;
        float wave1 = sin(pos.x * 0.22 + uTime * 0.45) * 1.8;
        float wave2 = sin(pos.x * 0.12 + pos.z * 0.09 + uTime * 0.30) * 2.2;
        float micro = sin(seed * 63.7 + uTime * 1.2) * 0.18;
        pos.y = wave1 + wave2 + micro;
        vec4 mv = modelViewMatrix * vec4(pos, 1.0);
        gl_Position = projectionMatrix * mv;
        gl_PointSize = uSize * (18.0 / -mv.z);
      }
    `,
        fragmentShader: `
      uniform vec3  uDot;
      varying float vOpacity;
      void main() {
        vec2  c = gl_PointCoord - 0.5;
        float d = length(c);
        if (d > 0.5) discard;
        vec3  col   = uDot;
        float alpha = smoothstep(0.5, 0.22, d) * vOpacity;
        gl_FragColor = vec4(col, alpha);
      }
    `,
        transparent: true,
        depthWrite: false,
      });

      const wavePoints = new THREE.Points(waveGeometry, waveMaterial);
      scene.add(wavePoints);

      const pairs: number[] = [];
      const pBase = waveGeometry.attributes.basePosition.array as Float32Array;
      const pSeed = waveGeometry.attributes.seed.array as Float32Array;

      for (let r = 0; r < rows - 1; r++) {
        for (let c = 0; c < cols - 1; c++) {
          const i = r * cols + c;
          const ir = i + 1;
          pairs.push(i, ir);
          const id = (r + 1) * cols + c;
          pairs.push(i, id);
        }
      }

      const lineCount = pairs.length / 2;
      const linePos = new Float32Array(lineCount * 2 * 3);
      const lineSeeds = new Float32Array(lineCount * 2);
      const lineOps = new Float32Array(lineCount * 2);

      for (let s = 0; s < lineCount; s++) {
        const a = pairs[s * 2];
        const b = pairs[s * 2 + 1];
        linePos[s * 6 + 0] = pBase[a * 3];
        linePos[s * 6 + 1] = pBase[a * 3 + 1];
        linePos[s * 6 + 2] = pBase[a * 3 + 2];
        linePos[s * 6 + 3] = pBase[b * 3];
        linePos[s * 6 + 4] = pBase[b * 3 + 1];
        linePos[s * 6 + 5] = pBase[b * 3 + 2];
        const seed = (pSeed[a] + pSeed[b]) * 0.5;
        lineSeeds[s * 2] = seed;
        lineSeeds[s * 2 + 1] = seed;
        const op = (opacities[a] + opacities[b]) * 0.5;
        lineOps[s * 2] = op;
        lineOps[s * 2 + 1] = op;
      }

      const linesGeometry = new THREE.BufferGeometry();
      linesGeometry.setAttribute("position", new THREE.BufferAttribute(linePos, 3));
      linesGeometry.setAttribute("lineSeed", new THREE.BufferAttribute(lineSeeds, 1));
      linesGeometry.setAttribute("lineOp", new THREE.BufferAttribute(lineOps, 1));

      const linesMaterial = new THREE.ShaderMaterial({
        uniforms: {
          uTime: { value: 0 },
          uCyan: { value: new THREE.Color(GLOW) },
          uViolet: { value: new THREE.Color(SPARK) },
          uFadeIn: { value: 0.0 },
        },
        vertexShader: `
      attribute float lineSeed;
      attribute float lineOp;
      uniform float uTime;
      varying float vIntensity;
      varying float vLineOp;
      varying float vSeed;
      void main() {
        vLineOp = lineOp;
        vSeed   = lineSeed;
        vec3 pos = position;
        float wave1 = sin(pos.x * 0.22 + uTime * 0.45) * 1.8;
        float wave2 = sin(pos.x * 0.12 + pos.z * 0.09 + uTime * 0.30) * 2.2;
        float micro = sin(lineSeed * 63.7 + uTime * 1.2) * 0.18;
        pos.y = wave1 + wave2 + micro;
        float flicker = sin(uTime * 9.0 + lineSeed * 47.3) * 0.5 + 0.5;
        float burst   = smoothstep(0.6, 1.0, flicker);
        float wavePeak = smoothstep(0.55, 1.0, (wave1 + wave2) / 4.0 + 0.5);
        vIntensity = wavePeak * burst * 0.45;
        gl_Position = projectionMatrix * modelViewMatrix * vec4(pos, 1.0);
      }
    `,
        fragmentShader: `
      uniform vec3  uCyan;
      uniform vec3  uViolet;
      uniform float uFadeIn;
      varying float vIntensity;
      varying float vLineOp;
      varying float vSeed;
      void main() {
        float base = vIntensity * vLineOp * uFadeIn;
        if (base < 0.015) discard;
        float hue = fract(vSeed * 3.7);
        vec3  col = mix(uCyan, uViolet, hue);
        gl_FragColor = vec4(col, base * 0.55);
      }
    `,
        transparent: true,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
      });

      const linesMesh = new THREE.LineSegments(linesGeometry, linesMaterial);
      scene.add(linesMesh);

      const onResize = () => {
        if (!host.isConnected) return;
        camera.aspect = host.clientWidth / host.clientHeight;
        camera.updateProjectionMatrix();
        renderer.setSize(host.clientWidth, host.clientHeight);
      };
      window.addEventListener("resize", onResize, { passive: true });

      let loadT = 0;

      const animate = () => {
        animationId = window.requestAnimationFrame(animate);
        const dt = Math.min(clock.getDelta(), 0.05);
        const t = clock.elapsedTime;

        loadT = Math.min(loadT + dt * 0.5, 1.0);
        const fadeIn = smoothstep(0, 1, loadT);
        if (loadT >= 0.98 && !loadedReportedRef.current) {
          loadedReportedRef.current = true;
          setIsLoaded(true);
        }

        const camDriftX = Math.sin(t * 0.07) * 0.6;
        const camDriftY = Math.sin(t * 0.05) * 0.25 + cameraBaseY;
        camera.position.set(camDriftX, camDriftY, cameraBaseZ + Math.sin(t * 0.04) * 0.4);
        camera.lookAt(0, 0, 0);

        waveMaterial.uniforms.uTime.value = t;
        waveMaterial.uniforms.uFadeIn.value = fadeIn;
        linesMaterial.uniforms.uTime.value = t;
        linesMaterial.uniforms.uFadeIn.value = fadeIn;

        renderer.render(scene, camera);
      };

      renderer.render(scene, camera);
      animate();

      teardown = () => {
        window.cancelAnimationFrame(animationId);
        window.removeEventListener("resize", onResize);
        const el = renderer.domElement;
        if (el.parentNode === host) host.removeChild(el);
        waveGeometry.dispose();
        waveMaterial.dispose();
        linesGeometry.dispose();
        linesMaterial.dispose();
        renderer.dispose();
      };
    };

    void start();

    return () => {
      cancelled = true;
      teardown?.();
    };
  }, []);

  return (
    <div className="relative h-screen min-h-[100dvh] w-full overflow-hidden bg-[var(--hero-surface)]">
      <div
        ref={canvasHostRef}
        className="pointer-events-none absolute inset-0 z-0"
        aria-hidden
      />
      <div
        className="pointer-events-none absolute inset-0 z-[2]"
        style={{ background: "var(--hero-vignette)" }}
      />
      {children != null ? (
        <div className="relative z-[3] flex h-full min-h-[100dvh] flex-col">
          {children}
        </div>
      ) : null}
      <div
        className="pointer-events-none absolute inset-0 z-[10] bg-[var(--hero-surface)] transition-[opacity] duration-[1800ms] ease-[cubic-bezier(0.4,0,0.2,1)]"
        style={{ opacity: isLoaded ? 0 : 1 }}
      />
    </div>
  );
}
