import type { BrandIconKey } from '../utils/agentVisuals';

interface AgentBrandIconProps {
  brand: BrandIconKey;
  className?: string;
}

export function AgentBrandIcon({ brand, className = 'h-5 w-5' }: AgentBrandIconProps) {
  switch (brand) {
    case 'claude':
      // Crisp 12-ray starburst mark
      return (
        <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
          <path
            d="M12 2.2v6.1M12 15.7v6.1M2.2 12h6.1M15.7 12h6.1M5.1 5.1l4.3 4.3M14.6 14.6l4.3 4.3M18.9 5.1l-4.3 4.3M9.4 14.6l-4.3 4.3M7.2 3.6l2.5 5.3M14.3 15.1l2.5 5.3M20.4 7.2l-5.3 2.5M8.9 14.3l-5.3 2.5"
            stroke="currentColor"
            strokeWidth="1.9"
            strokeLinecap="round"
          />
        </svg>
      );

    case 'codex':
      // Hexagonal interlocking blossom knot
      return (
        <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
          <circle cx="12" cy="12" r="2.7" stroke="currentColor" strokeWidth="1.7" />
          <path
            d="M12 3.3a4.3 4.3 0 0 1 4.1 3A4.3 4.3 0 0 1 19.8 11a4.3 4.3 0 0 1-1.3 4.9 4.3 4.3 0 0 1-4.8 4.4 4.3 4.3 0 0 1-5.8-1.4A4.3 4.3 0 0 1 4.2 13a4.3 4.3 0 0 1 1.3-4.9A4.3 4.3 0 0 1 12 3.3Z"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinejoin="round"
          />
          <path
            d="M12 5.5v3.8M17.6 8.8l-3.3 1.9M17.6 15.2l-3.3-1.9M12 18.5v-3.8M6.4 15.2l3.3-1.9M6.4 8.8l3.3 1.9"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinecap="round"
          />
        </svg>
      );

    case 'gemini':
      // Four-point concave sparkle star
      return (
        <svg viewBox="0 0 24 24" fill="currentColor" className={className} aria-hidden="true">
          <path d="M12 2.5c.8 5.2 4.3 8.7 9.5 9.5-5.2.8-8.7 4.3-9.5 9.5-.8-5.2-4.3-8.7-9.5-9.5 5.2-.8 8.7-4.3 9.5-9.5Z" />
        </svg>
      );

    case 'antigravity':
      // Floating delta wing + orbital ring
      return (
        <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
          <path
            d="M12 3.5 5.5 18.5l6.5-3.2 6.5 3.2L12 3.5Z"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinejoin="round"
          />
          <ellipse
            cx="12"
            cy="13.5"
            rx="8.2"
            ry="2.6"
            transform="rotate(-12 12 13.5)"
            stroke="currentColor"
            strokeWidth="1.4"
            strokeOpacity="0.8"
          />
        </svg>
      );

    case 'qwen':
      // Hexagonal crystal star
      return (
        <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
          <polygon
            points="12,2.8 19.8,7.4 19.8,16.6 12,21.2 4.2,16.6 4.2,7.4"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinejoin="round"
          />
          <path
            d="M12 7.2c.6 2.6 2.2 4.2 4.8 4.8-2.6.6-4.2 2.2-4.8 4.8-.6-2.6-2.2-4.2-4.8-4.8 2.6-.6 4.2-2.2 4.8-4.8Z"
            fill="currentColor"
          />
        </svg>
      );

    case 'deepseek':
      // Sleek wave / fin contour
      return (
        <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
          <path
            d="M4 14.5c2.2-5 6.8-8.5 12.2-8.5 1.8 0 3.1.8 3.8 2.1-1.9.7-3.2 2-3.8 3.8 1.4.4 2.4 1.3 2.8 2.6-2.3 2.7-5.8 4-9.6 4-2.5 0-4.4-.9-5.4-4Z"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinejoin="round"
          />
          <circle cx="13.2" cy="11.2" r="1.1" fill="currentColor" />
        </svg>
      );

    case 'opencode':
      // Code brackets with cursor underscore
      return (
        <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
          <path
            d="M8.5 6.5 3.5 12l5 5.5M15.5 6.5l5 5.5-5 5.5M10 15.5h4"
            stroke="currentColor"
            strokeWidth="1.9"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      );

    case 'aider':
      // Interlocking pair-programming nodes
      return (
        <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
          <circle cx="8.5" cy="12" r="4.5" stroke="currentColor" strokeWidth="1.8" />
          <circle cx="15.5" cy="12" r="4.5" stroke="currentColor" strokeWidth="1.8" />
          <circle cx="12" cy="12" r="1.4" fill="currentColor" />
        </svg>
      );

    case 'ollama':
      // Minimalist geometric llama silhouette
      return (
        <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
          <path
            d="M8.5 4.5v5M15.5 4.5v5M7 9.5h10a2.5 2.5 0 0 1 2.5 2.5v3.5a4.5 4.5 0 0 1-4.5 4.5H9a4.5 4.5 0 0 1-4.5-4.5V12A2.5 2.5 0 0 1 7 9.5Z"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <circle cx="9.6" cy="13.5" r="1" fill="currentColor" />
          <circle cx="14.4" cy="13.5" r="1" fill="currentColor" />
        </svg>
      );

    case 'openclaw':
      // Three bold diagonal claw marks
      return (
        <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
          <path
            d="M6 5.5c1.5 4.2 1.8 8.7 1 13M12 4.5c1.5 4.8 1.8 10 1 15M18 6c1.2 4 1.4 8.2.8 12.2"
            stroke="currentColor"
            strokeWidth="2.1"
            strokeLinecap="round"
          />
        </svg>
      );

    case 'cc-switch':
      // Bidirectional provider switch arrows
      return (
        <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
          <path
            d="M4.5 8.5h13m0 0-3-3m3 3-3 3M19.5 15.5h-13m0 0 3-3m-3 3 3 3"
            stroke="currentColor"
            strokeWidth="1.9"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      );

    case 'magpie':
      // Geometric origami bird wing
      return (
        <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
          <path
            d="M4 15.5 10.5 6l4.2 4.8L20 7.5 15.8 17H8.5L4 15.5Z"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinejoin="round"
          />
          <path d="M10.5 6 12 17" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
        </svg>
      );

    case 'cursor':
      // 3D geometric cursor pointer
      return (
        <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
          <path
            d="M5.5 4.5 19 10.5l-6.2 2.3-2.3 6.2-5-14.5Z"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinejoin="round"
          />
        </svg>
      );

    case 'windsurf':
      // Flowing dual-wave sail
      return (
        <svg viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
          <path
            d="M4.5 10.5c2.2-3 5.2-3 7.5 0s5.3 3 7.5 0M4.5 15.5c2.2-3 5.2-3 7.5 0s5.3 3 7.5 0"
            stroke="currentColor"
            strokeWidth="1.9"
            strokeLinecap="round"
          />
        </svg>
      );
  }
}
