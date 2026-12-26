package android.bluetooth;

import android.os.Binder;
import android.os.IBinder;
import android.os.IInterface;

/** Нужен только для компиляции: на ГУ берётся класс из framework прошивки. */
public interface IBluetooth extends IInterface {
    abstract class Stub extends Binder implements IBluetooth {
        @Override
        public IBinder asBinder() {
            return this;
        }
    }
}
