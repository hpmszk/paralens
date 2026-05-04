import { useEffect, useRef, useState, type ReactNode } from "react";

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

      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      if (cancelled || !host.isConnected) return;
      if (!host.clientWidth || !host.clientHeight) { setIsLoaded(true); return; }

      const BG     = 0x050508;
      const DOT    = 0xc8cdd8;
      const CYAN   = 0x00f5ff;
      const VIOLET = 0xbf5fff;
      const HOT    = 0xffffff;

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
        renderer = new THREE.WebGLRenderer({ antialias: false, powerPreference: "high-performance" });
      } catch { setIsLoaded(true); return; }
      if (!renderer.getContext()) { renderer.dispose(); setIsLoaded(true); return; }
      renderer.setSize(host.clientWidth, host.clientHeight);
      renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
      host.appendChild(renderer.domElement);

      // ── cursor tracking ───────────────────────────────────────────────────
      const cursorWorld  = new THREE.Vector3(9999, 0, 9999);
      const cursorTarget = new THREE.Vector3(9999, 0, 9999);
      const raycaster    = new THREE.Raycaster();
      const ndcMouse     = new THREE.Vector2();
      const groundPlane  = new THREE.Plane(new THREE.Vector3(0, 1, 0), 0);

      const onMouseMove = (e: MouseEvent) => {
        const rect = host.getBoundingClientRect();
        ndcMouse.x =  ((e.clientX - rect.left)  / rect.width)  * 2 - 1;
        ndcMouse.y = -((e.clientY - rect.top)   / rect.height) * 2 + 1;
        raycaster.setFromCamera(ndcMouse, camera);
        const hit = new THREE.Vector3();
        if (raycaster.ray.intersectPlane(groundPlane, hit)) {
          cursorTarget.copy(hit);
        }
      };
      const onMouseLeave = () => {
        cursorTarget.set(9999, 0, 9999);
      };
      host.addEventListener("mousemove", onMouseMove, { passive: true });
      host.addEventListener("mouseleave", onMouseLeave, { passive: true });

      // ── grid geometry ─────────────────────────────────────────────────────
      const GRID_W = 90;
      const GRID_D = 55;
      const STEP   = 0.52;
      const cols   = Math.floor(GRID_W / STEP);
      const rows   = Math.floor(GRID_D / STEP);
      const N      = cols * rows;

      const positions = new Float32Array(N * 3);
      const basePos   = new Float32Array(N * 3);
      const opacities = new Float32Array(N);
      const seeds     = new Float32Array(N);

      let idx = 0;
      for (let r = 0; r < rows; r++) {
        for (let c = 0; c < cols; c++) {
          const x = (c - cols / 2) * STEP;
          const z = (r - rows / 2) * STEP;
          basePos[idx * 3]     = x;
          basePos[idx * 3 + 1] = 0;
          basePos[idx * 3 + 2] = z;
          positions[idx * 3]     = x;
          positions[idx * 3 + 1] = 0;
          positions[idx * 3 + 2] = z;
          const dz  = Math.abs(z) / (GRID_D / 2);
          const dx  = Math.abs(x) / (GRID_W / 2);
          const rad = Math.sqrt(dx * dx + dz * dz);
          opacities[idx] = Math.max(0, 1 - Math.pow(rad, 1.6) * 0.9);
          seeds[idx]     = Math.random();
          idx++;
        }
      }

      // ── dot material ──────────────────────────────────────────────────────
      const waveGeometry = new THREE.BufferGeometry();
      waveGeometry.setAttribute("position",     new THREE.BufferAttribute(positions, 3));
      waveGeometry.setAttribute("basePosition", new THREE.BufferAttribute(basePos,   3));
      waveGeometry.setAttribute("opacity",      new THREE.BufferAttribute(opacities, 1));
      waveGeometry.setAttribute("seed",         new THREE.BufferAttribute(seeds,     1));

      const waveMaterial = new THREE.ShaderMaterial({
        uniforms: {
          uTime:    { value: 0 },
          uDot:     { value: new THREE.Color(DOT)    },
          uCyan:    { value: new THREE.Color(CYAN)   },
          uViolet:  { value: new THREE.Color(VIOLET) },
          uHot:     { value: new THREE.Color(HOT)    },
          uSize:    { value: 3.2 * Math.min(window.devicePixelRatio, 2) },
          uFadeIn:  { value: 0.0 },
          uCursor:  { value: new THREE.Vector3(9999, 0, 9999) },
        },
        vertexShader: `
          attribute float opacity;
          attribute vec3  basePosition;
          attribute float seed;
          uniform float   uTime;
          uniform float   uSize;
          uniform float   uFadeIn;
          uniform vec3    uCursor;
          varying float   vOpacity;
          varying float   vCursorInfluence;

          void main() {
            float wave1 = sin(basePosition.x * 0.22 + uTime * 0.45) * 1.8;
            float wave2 = sin(basePosition.x * 0.12 + basePosition.z * 0.09 + uTime * 0.30) * 2.2;
            float micro = sin(seed * 63.7 + uTime * 1.2) * 0.18;
            float waveY = wave1 + wave2 + micro;

            vec3 pos = basePosition;
            pos.y = waveY;

            // cursor interaction
            float dist   = length(vec2(pos.x - uCursor.x, pos.z - uCursor.z));
            float inner  = smoothstep(7.0, 0.0, dist);   // full lift at <0 units
            float outer  = smoothstep(12.0, 0.0, dist);  // glow falls off at 12
            float lift   = inner * 4.5;                   // max Y lift
            float ripple = sin(dist * 1.4 - uTime * 5.0) * 0.6 * outer * (1.0 - inner);
            pos.y += lift + ripple;

            vOpacity         = opacity * uFadeIn;
            vCursorInfluence = outer;

            vec4 mv       = modelViewMatrix * vec4(pos, 1.0);
            gl_Position   = projectionMatrix * mv;
            float sizeBoost = 1.0 + inner * 2.2;
            gl_PointSize  = uSize * sizeBoost * (18.0 / -mv.z);
          }
        `,
        fragmentShader: `
          uniform vec3  uDot;
          uniform vec3  uCyan;
          uniform vec3  uViolet;
          uniform vec3  uHot;
          uniform float uFadeIn;
          varying float vOpacity;
          varying float vCursorInfluence;

          void main() {
            vec2  c = gl_PointCoord - 0.5;
            float d = length(c);
            if (d > 0.5) discard;

            float core  = smoothstep(0.5, 0.18, d);
            float halo  = smoothstep(0.5, 0.0,  d) * vCursorInfluence;

            // blend base color → cyan → hot white toward cursor
            vec3 baseCol = uDot;
            vec3 glowCol = mix(uCyan, uViolet, fract(vCursorInfluence * 1.7));
            vec3 col     = mix(baseCol, glowCol, vCursorInfluence * 0.85);
            col          = mix(col, uHot, smoothstep(0.6, 1.0, vCursorInfluence) * 0.5);

            // extra halo bloom ring
            float bloom  = halo * 0.6;
            col         += uCyan * bloom;

            float alpha  = (core + bloom * 0.4) * vOpacity;
            gl_FragColor = vec4(col, alpha);
          }
        `,
        transparent: true,
        depthWrite:  false,
        blending:    THREE.AdditiveBlending,
      });

      const wavePoints = new THREE.Points(waveGeometry, waveMaterial);
      scene.add(wavePoints);

      // ── line geometry ─────────────────────────────────────────────────────
      const pairs: number[] = [];
      const pBase = waveGeometry.attributes.basePosition.array as Float32Array;
      const pSeed = waveGeometry.attributes.seed.array      as Float32Array;

      for (let r = 0; r < rows - 1; r++) {
        for (let c = 0; c < cols - 1; c++) {
          const i  = r * cols + c;
          pairs.push(i, i + 1);
          pairs.push(i, (r + 1) * cols + c);
        }
      }

      const lineCount = pairs.length / 2;
      const linePos   = new Float32Array(lineCount * 2 * 3);
      const lineSeeds = new Float32Array(lineCount * 2);
      const lineOps   = new Float32Array(lineCount * 2);

      for (let s = 0; s < lineCount; s++) {
        const a = pairs[s * 2], b = pairs[s * 2 + 1];
        linePos[s * 6 + 0] = pBase[a * 3];     linePos[s * 6 + 1] = pBase[a * 3 + 1]; linePos[s * 6 + 2] = pBase[a * 3 + 2];
        linePos[s * 6 + 3] = pBase[b * 3];     linePos[s * 6 + 4] = pBase[b * 3 + 1]; linePos[s * 6 + 5] = pBase[b * 3 + 2];
        const seed = (pSeed[a] + pSeed[b]) * 0.5;
        lineSeeds[s * 2] = seed; lineSeeds[s * 2 + 1] = seed;
        const op = (opacities[a] + opacities[b]) * 0.5;
        lineOps[s * 2] = op; lineOps[s * 2 + 1] = op;
      }

      const linesGeometry = new THREE.BufferGeometry();
      linesGeometry.setAttribute("position", new THREE.BufferAttribute(linePos,   3));
      linesGeometry.setAttribute("lineSeed", new THREE.BufferAttribute(lineSeeds, 1));
      linesGeometry.setAttribute("lineOp",   new THREE.BufferAttribute(lineOps,   1));

      const linesMaterial = new THREE.ShaderMaterial({
        uniforms: {
          uTime:   { value: 0 },
          uCyan:   { value: new THREE.Color(CYAN)   },
          uViolet: { value: new THREE.Color(VIOLET) },
          uFadeIn: { value: 0.0 },
          uCursor: { value: new THREE.Vector3(9999, 0, 9999) },
        },
        vertexShader: `
          attribute float lineSeed;
          attribute float lineOp;
          uniform float   uTime;
          uniform vec3    uCursor;
          varying float   vIntensity;
          varying float   vLineOp;
          varying float   vSeed;
          varying float   vCursorGlow;

          void main() {
            vLineOp = lineOp;
            vSeed   = lineSeed;
            vec3 pos = position;
            float wave1 = sin(pos.x * 0.22 + uTime * 0.45) * 1.8;
            float wave2 = sin(pos.x * 0.12 + pos.z * 0.09 + uTime * 0.30) * 2.2;
            float micro = sin(lineSeed * 63.7 + uTime * 1.2) * 0.18;
            pos.y = wave1 + wave2 + micro;

            // cursor lift on lines
            float dist   = length(vec2(pos.x - uCursor.x, pos.z - uCursor.z));
            float inner  = smoothstep(7.0,  0.0, dist);
            float outer  = smoothstep(12.0, 0.0, dist);
            float ripple = sin(dist * 1.4 - uTime * 5.0) * 0.6 * outer * (1.0 - inner);
            pos.y += inner * 4.5 + ripple;

            float flicker  = sin(uTime * 9.0 + lineSeed * 47.3) * 0.5 + 0.5;
            float burst    = smoothstep(0.6, 1.0, flicker);
            float wavePeak = smoothstep(0.55, 1.0, (wave1 + wave2) / 4.0 + 0.5);
            vIntensity     = wavePeak * burst * 0.45;
            vCursorGlow    = outer;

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
          varying float vCursorGlow;

          void main() {
            float cursorBoost = vCursorGlow * 1.8;
            float base = max(vIntensity, vCursorGlow * 0.6) * vLineOp * uFadeIn;
            if (base < 0.008) discard;

            float hue = fract(vSeed * 3.7);
            vec3 col  = mix(uCyan, uViolet, hue);

            // near cursor: push colour toward pure cyan + boost
            col = mix(col, uCyan, vCursorGlow * 0.7);
            col = col + uCyan * cursorBoost * 0.3;

            gl_FragColor = vec4(col, base * 0.65);
          }
        `,
        transparent: true,
        depthWrite:  false,
        blending:    THREE.AdditiveBlending,
      });

      const linesMesh = new THREE.LineSegments(linesGeometry, linesMaterial);
      scene.add(linesMesh);

      // ── resize ────────────────────────────────────────────────────────────
      const onResize = () => {
        if (!host.isConnected) return;
        camera.aspect = host.clientWidth / host.clientHeight;
        camera.updateProjectionMatrix();
        renderer.setSize(host.clientWidth, host.clientHeight);
      };
      window.addEventListener("resize", onResize, { passive: true });

      waveMaterial.uniforms.uFadeIn.value  = 1.0;
      linesMaterial.uniforms.uFadeIn.value = 1.0;
      if (!loadedReportedRef.current) { loadedReportedRef.current = true; setIsLoaded(true); }

      // ── render loop ───────────────────────────────────────────────────────
      const animate = () => {
        animationId = window.requestAnimationFrame(animate);
        clock.getDelta();
        const t = clock.elapsedTime;

        // smooth cursor lerp
        cursorWorld.lerp(cursorTarget, 0.08);
        waveMaterial.uniforms.uCursor.value.copy(cursorWorld);
        linesMaterial.uniforms.uCursor.value.copy(cursorWorld);

        const camDriftX = Math.sin(t * 0.07) * 0.6;
        const camDriftY = Math.sin(t * 0.05) * 0.25 + cameraBaseY;
        camera.position.set(camDriftX, camDriftY, cameraBaseZ + Math.sin(t * 0.04) * 0.4);
        camera.lookAt(0, 0, 0);

        waveMaterial.uniforms.uTime.value  = t;
        linesMaterial.uniforms.uTime.value = t;

        renderer.render(scene, camera);
      };

      renderer.render(scene, camera);
      animate();

      teardown = () => {
        window.cancelAnimationFrame(animationId);
        window.removeEventListener("resize", onResize);
        host.removeEventListener("mousemove", onMouseMove);
        host.removeEventListener("mouseleave", onMouseLeave);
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
    return () => { cancelled = true; teardown?.(); };
  }, []);

  return (
    <div className="relative h-full w-full overflow-hidden bg-[var(--hero-surface)]">
      <div
        ref={canvasHostRef}
        className="absolute inset-0 z-0"
        aria-hidden
      />
      <div
        className="pointer-events-none absolute inset-0 z-[2]"
        style={{ background: "var(--hero-vignette)" }}
      />
      {children != null ? (
        <div className="pointer-events-none relative z-[3] flex h-full flex-col">
          {children}
        </div>
      ) : null}
      <div
        className="pointer-events-none absolute inset-0 z-[10] bg-[var(--hero-surface)] transition-[opacity] duration-[150ms] ease-out"
        style={{ opacity: isLoaded ? 0 : 1 }}
      />
    </div>
  );
}
