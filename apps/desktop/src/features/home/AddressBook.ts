import { createContext } from 'react';
import type { Support } from './support';

// The picker lives in a route. Its perch must survive route changes.
export const AddressBook = createContext<{
  inspect: (open: boolean) => void;
  support: Support;
} | null>(null);
