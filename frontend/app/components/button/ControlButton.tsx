/**
 * A square button for control panel items.
 */
export default function ControlButton({
  children,
  ...buttonProps
}: React.ComponentProps<"button">) {
  return (
    <button
      {...buttonProps}
      className="size-10 text-xl bg-muted hover:bg-primary cursor-pointer sm:size-12 sm:text-2xl"
    >
      {children}
    </button>
  )
}
