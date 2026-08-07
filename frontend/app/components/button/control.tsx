
/**
 * A square button for control panel items.
 */
export default function ControlButton({ children }: { children?: React.ReactNode }) {
  return (
    <button className="w-12 h-12 text-2xl bg-neutral hover:bg-emphasis cursor-pointer">
      {children}
    </button>
  )
}
