type ControlButtonProps = {
  children?: React.ReactNode;
  onClick?: () => void;
}

/**
 * A square button for control panel items.
 */
export default function ControlButton({ children, onClick, }: ControlButtonProps) {
  return (
    <button onClick={onClick} className="w-12 h-12 text-2xl bg-muted hover:bg-primary cursor-pointer">
      {children}
    </button>
  )
}
