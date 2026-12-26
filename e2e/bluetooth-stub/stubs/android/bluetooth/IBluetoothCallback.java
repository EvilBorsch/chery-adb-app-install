package android.bluetooth;

import android.os.IInterface;
import android.os.RemoteException;

/** Нужен только для компиляции: на ГУ берётся класс из framework прошивки. */
public interface IBluetoothCallback extends IInterface {
    void onBluetoothStateChange(int previousState, int newState) throws RemoteException;
}
