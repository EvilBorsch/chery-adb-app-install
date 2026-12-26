package com.android.bluetooth.btservice;

import android.accounts.Account;
import android.accounts.AccountManager;
import android.app.Service;
import android.bluetooth.IBluetooth;
import android.bluetooth.IBluetoothCallback;
import android.content.Intent;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.Parcel;
import android.os.RemoteException;
import android.util.Log;

/**
 * Заменяет службу Bluetooth DesaySV, которой нужен контроллер. Включается и выключается по команде
 * BluetoothManagerService прошивки и держит PBAP-аккаунт подключённого телефона.
 */
public class AdapterService extends Service {
    private static final int STATE_OFF = 10;
    private static final int STATE_ON = 12;
    private static final long SWITCH_DELAY_MS = 800;
    private static final Account PHONE =
            new Account("AA:BB:CC:DD:EE:FF", "com.android.bluetooth.pbapsink");

    private final Handler handler = new Handler(Looper.getMainLooper());
    private volatile int state = STATE_OFF;
    private volatile IBluetoothCallback callback;

    private final IBluetooth.Stub binder = new IBluetooth.Stub() {
        public int getState() {
            return state;
        }

        public boolean enable(boolean quietMode) {
            switchTo(STATE_ON);
            return true;
        }

        public boolean disable() {
            switchTo(STATE_OFF);
            return true;
        }

        public String getAddress() {
            return "02:00:00:00:00:01";
        }

        public String getName() {
            return "Tenet T8";
        }

        public void registerCallback(IBluetoothCallback newCallback) {
            callback = newCallback;
        }

        public void unregisterCallback(IBluetoothCallback oldCallback) {
            callback = null;
        }

        // Прошивка зовёт десятки других методов: отвечаем на них нулём, иначе служба упадёт.
        @Override
        protected boolean onTransact(int code, Parcel data, Parcel reply, int flags)
                throws RemoteException {
            try {
                return super.onTransact(code, data, reply, flags);
            } catch (AbstractMethodError notImplemented) {
                if (reply != null) {
                    reply.setDataSize(0);
                    reply.writeNoException();
                    reply.writeInt(0);
                }
                return true;
            }
        }
    };

    private void switchTo(int newState) {
        handler.postDelayed(() -> {
            int previousState = state;
            state = newState;
            AccountManager accounts = AccountManager.get(this);
            if (newState == STATE_ON) {
                accounts.addAccountExplicitly(PHONE, null, null);
            } else {
                accounts.removeAccountExplicitly(PHONE);
            }
            try {
                callback.onBluetoothStateChange(previousState, newState);
            } catch (RemoteException error) {
                Log.e("BluetoothStub", "BluetoothManagerService is gone", error);
            }
        }, SWITCH_DELAY_MS);
    }

    @Override
    public IBinder onBind(Intent intent) {
        return binder;
    }
}
