/**
 * A square button for control panel items.
 */
export default function ControlButton({ children, ...buttonProps }: React.ComponentProps<"button">) {
  return (
    <button
      {...buttonProps}
      className="w-12 h-12 text-2xl bg-muted hover:bg-primary cursor-pointer"
    >
      {children}
    </button>
  )
}
