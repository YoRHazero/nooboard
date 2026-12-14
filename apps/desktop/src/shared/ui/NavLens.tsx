import { useId, useLayoutEffect, useRef, type ReactNode } from 'react';
import { displacementScale, lensMap } from './lens';

/**
 * WebKit cannot reliably use an SVG displacement map as a backdrop filter.
 * Instead filter the actual navigation layer under the moving glass. This
 * keeps one set of native hit targets and never samples clipboard content.
 */
export function NavLens({ children }: { children: ReactNode }) {
  const source = useRef<HTMLDivElement>(null);
  const field = useRef<SVGFEImageElement>(null);
  const id = 'nav-' + useId().replace(/[^a-z0-9]/gi, '');
  useLayoutEffect(() => {
    const bed = source.current!;
    const map = field.current!;
    const marker = bed.previousElementSibling as HTMLElement;
    const sizes = new Map<string, string>();
    let frame = 0;
    let lastGeometry = '';
    let lastSize = '';
    let refresh = false;
    const media = matchMedia('(prefers-reduced-motion: reduce)');
    function update() {
      frame = 0;
      if (
        // Refraction follows an intentional drag. During navigation the
        // highlight moves under stationary text, including the pending count.
        !bed.querySelector('[data-candidate]') ||
        marker.hidden ||
        media.matches ||
        document.documentElement.dataset.reducedMotion === 'true'
      ) {
        bed.style.filter = '';
        lastGeometry = '';
        return;
      }
      const w = parseInt(marker.style.width, 10),
        h = parseInt(marker.style.height, 10);
      if (!w || !h) return;
      const key = w + 'x' + h;
      if (!sizes.has(key)) {
        const url = lensMap(w, h);
        if (!url) {
          bed.style.filter = '';
          lastGeometry = '';
          return;
        }
        if (sizes.size >= 6) sizes.clear();
        sizes.set(key, url);
      }
      const bounds = marker.getBoundingClientRect(),
        base = bed.getBoundingClientRect();
      const x = bounds.left - base.left,
        y = bounds.top - base.top;
      const geometry = [key, x, y, bounds.width, bounds.height].join(':');
      if (geometry !== lastGeometry) {
        lastGeometry = geometry;
        if (lastSize !== key) {
          map.setAttribute('href', sizes.get(key)!);
          lastSize = key;
        }
        map.setAttribute('x', String(x));
        map.setAttribute('y', String(y));
        map.setAttribute('width', String(bounds.width));
        map.setAttribute('height', String(bounds.height));
        // WebKit caches the composited SVG filter even after feImage moves.
        // Change the filter list without changing opacity or forcing layout.
        refresh = !refresh;
        bed.style.filter = 'url(#' + id + ')' + (refresh ? ' opacity(1)' : '');
      }
      if (marker.getAnimations().some((a) => a.playState === 'running')) request();
    }
    function request() {
      frame ||= requestAnimationFrame(update);
    }
    const observer = new MutationObserver(request);
    observer.observe(marker, { attributes: true, attributeFilter: ['style', 'hidden'] });
    observer.observe(bed, { subtree: true, attributes: true, attributeFilter: ['data-candidate'] });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-reduced-motion'],
    });
    media.addEventListener('change', request);
    marker.addEventListener('transitionrun', request);
    marker.addEventListener('transitionend', request);
    request();
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      media.removeEventListener('change', request);
      marker.removeEventListener('transitionrun', request);
      marker.removeEventListener('transitionend', request);
    };
  }, [id]);
  return (
    <>
      <div className="lens-source" ref={source}>
        {children}
      </div>
      <svg
        aria-hidden="true"
        width="0"
        height="0"
        style={{ position: 'absolute', pointerEvents: 'none' }}
      >
        <defs>
          <filter
            id={id}
            colorInterpolationFilters="sRGB"
            primitiveUnits="userSpaceOnUse"
            x="-5%"
            y="-20%"
            width="110%"
            height="140%"
          >
            <feFlood floodColor="#808080" result="base" />
            <feImage ref={field} preserveAspectRatio="none" result="map" />
            <feComposite in="map" in2="base" operator="over" result="field" />
            <feDisplacementMap
              in="SourceGraphic"
              in2="field"
              xChannelSelector="R"
              yChannelSelector="G"
              scale={displacementScale}
            />
          </filter>
        </defs>
      </svg>
    </>
  );
}
