import { createContext } from 'react';

// The picker lives in a route. Its perch must survive route changes.
export const AddressBook = createContext<(open: boolean) => void>(() => {});
