/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        window: "#0C0D12",
        base: "#13141A",
        surface: "#1A1B21",
        raised: "#22232C",
        hover: "#282A34",
        active: "#2F313B",
        line: "#383A44",
        "line-strong": "#464752",
        dim: "#6C6E7A",
        muted: "#797B87",
        soft: "#B1B3C0",
        ink: "#EDEEF3",
        accent: "rgb(var(--accent-rgb) / <alpha-value>)",
        "accent-dim": "rgb(var(--accent-dim-rgb) / <alpha-value>)",
        good: "#00FF65",
        bad: "#FF4D4F",
        gold: "#FFBD2E",
      },
      fontFamily: {
        sans: ["DM Sans", "Inter", "system-ui", "sans-serif"],
        mono: ["JetBrains Mono", "ui-monospace", "monospace"],
      },
      borderRadius: {
        lg: "10px",
        xl: "14px",
      },
      keyframes: {
        "fade-in": { from: { opacity: "0" }, to: { opacity: "1" } },
        "slide-up": {
          from: { opacity: "0", transform: "translateY(6px)" },
          to: { opacity: "1", transform: "translateY(0)" },
        },
        shimmer: {
          "100%": { transform: "translateX(100%)" },
        },
      },
      animation: {
        "fade-in": "fade-in .18s ease-out",
        "slide-up": "slide-up .22s cubic-bezier(.2,0,0,1)",
      },
    },
  },
  plugins: [],
};
