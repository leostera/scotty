// Decision hook resolving ResourceManager's `any { prepare, abort }` choice.
// Returns branch index: 0 = prepare (send Prepared to tm), 1 = local abort.
export async function decideResourceManager({ id, state, input }) {
  if (input && input.forceAbort) {
    return 1;
  }
  return state.phase === "Working" ? 0 : 1;
}
